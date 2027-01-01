//! The fold-time worktree removal (t42): a closed ticket's `prog/<slug>/<id>`
//! worktree goes once its work is on `origin/<base>`.
//!
//! The gates are the content and local gates of
//! `~/.claude/skills/worktree-sweep/sweep.py`: a clean tree, HEAD (or its
//! squashed content) on origin, no process inside, never `--force`. Two of
//! sweep.py's gates are dropped on purpose: the idle-hours guard (a closed
//! ticket with no running launch has ended) and the release-tag gate (about
//! deployment, not about losing work). A probe that cannot answer is
//! UNKNOWN and never removes. Removals are written to sweep.py's own
//! `removing.jsonl` and `removed.jsonl`, so its process stop sees them.
//!
//! Every external command goes through [`Runner`], so tests stub the
//! processes; the git cases of the tests run on real temporary repositories.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_core::procs::interrupt::Interrupt;
use greenlift_core::procs::{
    interrupt, run_interruptible, run_read_with_timeout, run_with_timeout, Ended, RunError,
};
use serde_json::json;

use super::say::{say, shown_path};
use super::Effects;

mod fetch;
mod gates;

pub(crate) use gates::*;

pub mod give_back;
pub mod lossless;
pub mod push;

/// What a probe printed, or why it could not run.
pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Why a [`Runner::read`] gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadFailure {
    /// A deferred signal ended it: nothing is known and nothing failed.
    Interrupted,
    /// The process could not be spawned: it did nothing.
    Unstarted(String),
    /// A wait failure, lost output, a timeout, or a death by a signal nobody
    /// deferred.
    Failed(String),
}

impl From<RunError> for ReadFailure {
    fn from(error: RunError) -> Self {
        let cause = error.to_string();
        match error {
            RunError::Spawn(_) => Self::Unstarted(cause),
            RunError::Wait(_) | RunError::ReaderPanicked(_) | RunError::PromptWrite(_) => {
                Self::Failed(cause)
            }
        }
    }
}

/// Runs one external command with a wall timeout; `Err` is a spawn or wait
/// failure, lost output, a timeout, or a death by a signal nobody deferred.
/// For [`Runner::run`] on [`RealProbes`] it is also a run a deferred signal
/// cancelled.
pub trait Runner {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, String>;

    /// [`Runner::run`] for a command that changes nothing but
    /// remote-tracking refs, which a deferred signal may therefore end.
    fn read(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        wall: Duration,
    ) -> Result<Out, ReadFailure> {
        self.run(program, args, cwd, wall)
            .map_err(ReadFailure::Failed)
    }

    /// [`Runner::read`] of `git <args>`, a `git fetch`: on the real
    /// processes, a fetch stopped by SIGKILL has the ref locks it left
    /// removed ([`fetch::fetch_process`]). A runner that wraps another
    /// forwards this method too: the default reaches the inner `read` and
    /// skips the sweep.
    fn fetch(&self, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, ReadFailure> {
        self.read("git", args, cwd, wall)
    }
}

/// The real processes.
pub struct Real;

impl Runner for Real {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, String> {
        run_process((program, args), cwd, wall, Cancel::Never, None)
    }

    fn read(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        wall: Duration,
    ) -> Result<Out, ReadFailure> {
        read_process((program, args), cwd, wall)
    }

    fn fetch(&self, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, ReadFailure> {
        fetch::fetch_process(args, cwd, wall)
    }
}

/// [`Real`], for probes alone: a deferred signal ends the one under way.
pub struct RealProbes;

impl Runner for RealProbes {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, String> {
        run_process((program, args), cwd, wall, Cancel::OnSignal, None)
    }

    fn read(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        wall: Duration,
    ) -> Result<Out, ReadFailure> {
        read_process((program, args), cwd, wall)
    }

    fn fetch(&self, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, ReadFailure> {
        fetch::fetch_process(args, cwd, wall)
    }
}

impl RealProbes {
    /// [`Runner::run`] with one variable set for the child alone.
    pub fn run_with_env(
        &self,
        command: (&str, &[&str]),
        cwd: &Path,
        wall: Duration,
        variable: (&str, &OsStr),
    ) -> Result<Out, String> {
        run_process(command, cwd, wall, Cancel::OnSignal, Some(variable))
    }
}

/// Whether a deferred signal ends a [`run_process`] child.
#[derive(Debug, Clone, Copy)]
enum Cancel {
    /// The child runs to its end, and no second signal is held back for it.
    Never,
    OnSignal,
}

fn run_process(
    (program, args): (&str, &[&str]),
    cwd: &Path,
    wall: Duration,
    cancel: Cancel,
    variable: Option<(&str, &OsStr)>,
) -> Result<Out, String> {
    let mut command = std::process::Command::new(program);
    command.args(args).current_dir(cwd);
    if let Some((key, value)) = variable {
        command.env(key, value);
    }
    let end = match cancel {
        Cancel::Never => run_with_timeout(command, wall, None, None),
        Cancel::OnSignal => run_interruptible(command, wall, None),
    }
    .map_err(|e| e.to_string())?;
    match end.ended {
        Ended::Exited(code) => Ok(Out {
            code,
            stdout: end.stdout,
            stderr: end.stderr,
        }),
        other => Err(other.describe()),
    }
}

/// A read the deferred interrupt flag ends.
fn read_process(
    (program, args): (&str, &[&str]),
    cwd: &Path,
    wall: Duration,
) -> Result<Out, ReadFailure> {
    let mut command = std::process::Command::new(program);
    command.args(args).current_dir(cwd);
    let end = run_read_with_timeout(command, wall, interrupt::flag())?;
    let code = read_code(end.ended, interrupt::pending())?;
    Ok(Out {
        code,
        stdout: end.stdout,
        stderr: end.stderr,
    })
}

/// The exit code of a read that `ended` so. With a signal `pending`, anything
/// but success is the signal's doing: one sent to the whole process group or
/// cgroup ends the child before the cancel does.
fn read_code(ended: Ended, pending: Option<Interrupt>) -> Result<i32, ReadFailure> {
    match (ended, pending) {
        (Ended::Exited(0), _) => Ok(0),
        (Ended::Cancelled, _)
        | (Ended::Exited(_) | Ended::TimedOut | Ended::Signalled, Some(_)) => {
            Err(ReadFailure::Interrupted)
        }
        (Ended::Exited(code), None) => Ok(code),
        (other @ (Ended::TimedOut | Ended::Signalled), None) => {
            Err(ReadFailure::Failed(other.describe()))
        }
    }
}

pub(crate) const FETCH_WALL: Duration = Duration::from_secs(60);
pub(crate) const PROBE_WALL: Duration = Duration::from_secs(20);
/// `git worktree remove` has no timeout in sweep.py: a killed git half
/// deletes the tree. An hour stands for "none" here.
const REMOVE_WALL: Duration = Duration::from_secs(3600);
/// Removals one pass makes; the rest are reported `deferred`.
pub const MAX_REMOVALS: usize = 5;

/// One entry of `git worktree list --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: Option<String>,
    pub locked: bool,
    pub prunable: bool,
}

/// The worktrees `git worktree list --porcelain` printed, main first.
pub fn parse_worktrees(text: &str) -> Vec<Worktree> {
    let mut all: Vec<Worktree> = Vec::new();
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            all.push(Worktree {
                path: PathBuf::from(path),
                branch: None,
                locked: false,
                prunable: false,
            });
        } else if let Some(last) = all.last_mut() {
            if let Some(branch) = line.strip_prefix("branch ") {
                last.branch = Some(branch.to_string());
            } else if line == "locked" || line.starts_with("locked ") {
                last.locked = true;
            } else if line == "prunable" || line.starts_with("prunable ") {
                last.prunable = true;
            }
        }
    }
    all
}

/// What became of one worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Removed(u64),
    Would(u64),
    Kept(String),
    /// An ended ticket's worktree holds this many edits that are not junk
    /// (f209): kept, and the drive holds and pages the ticket.
    Dirty(usize),
    /// A probe could not answer: kept, and the pass exits 1.
    Unknown(String),
    /// The removal itself failed: kept, and the pass exits 1.
    Failed(String),
    Deferred,
}

/// One worktree's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub branch: String,
    pub path: PathBuf,
    pub verdict: Verdict,
}

impl Entry {
    /// The report lines: the verdict, then the path indented.
    pub fn lines(&self) -> Vec<String> {
        let head = match &self.verdict {
            Verdict::Removed(bytes) => format!(
                "removed {} {}",
                self.branch,
                super::disk_floor::human(*bytes)
            ),
            Verdict::Would(bytes) => format!(
                "would remove {} {}",
                self.branch,
                super::disk_floor::human(*bytes)
            ),
            Verdict::Kept(why) | Verdict::Failed(why) => {
                format!("kept {}: {why}", self.branch)
            }
            Verdict::Dirty(files) => {
                format!("HELD dirty worktree {}: {files} files", self.path.display())
            }
            Verdict::Unknown(why) => format!("kept {}: UNKNOWN: {why}", self.branch),
            Verdict::Deferred => format!("kept {}: deferred to the next pass", self.branch),
        };
        vec![head, format!("  {}", self.path.display())]
    }

    pub fn json(&self) -> serde_json::Value {
        let (outcome, bytes, why) = match &self.verdict {
            Verdict::Removed(size) => ("removed", Some(*size), None),
            Verdict::Would(size) => ("would_remove", Some(*size), None),
            Verdict::Kept(reason) => ("kept", None, Some(reason.clone())),
            Verdict::Unknown(reason) => ("unknown", None, Some(reason.clone())),
            Verdict::Failed(reason) => ("failed", None, Some(reason.clone())),
            Verdict::Dirty(files) => ("dirty", None, Some(format!("{files} files"))),
            Verdict::Deferred => ("deferred", None, None),
        };
        json!({"branch": self.branch, "path": self.path, "result": outcome, "bytes": bytes, "reason": why})
    }
}

/// What one reap pass did.
#[derive(Debug, Default)]
pub struct Reaped {
    pub entries: Vec<Entry>,
    /// A line for the whole pass (busy, sweep running) instead of entries.
    pub note: Option<String>,
    /// The full size of each removed worktree, for the repository's
    /// footprint (f200). A worktree whose dependencies were given back and
    /// not reinstalled is left out: its size is not a ticket's.
    pub measures: Vec<super::worktree_budget::NewMeasure>,
}

impl Reaped {
    pub fn freed(&self) -> u64 {
        self.entries
            .iter()
            .map(|entry| match entry.verdict {
                Verdict::Removed(size) | Verdict::Would(size) => size,
                Verdict::Kept(_)
                | Verdict::Dirty(_)
                | Verdict::Unknown(_)
                | Verdict::Failed(_)
                | Verdict::Deferred => 0,
            })
            .sum()
    }

    pub fn removed(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| matches!(e.verdict, Verdict::Removed(_) | Verdict::Would(_)))
            .count()
    }

    /// True when the pass could not look (an UNKNOWN note) at all.
    pub fn note_is_unknown(&self) -> bool {
        self.note
            .as_deref()
            .is_some_and(|note| note.starts_with("UNKNOWN"))
    }

    /// True when a gate read UNKNOWN or a removal failed.
    pub fn troubled(&self) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(e.verdict, Verdict::Unknown(_) | Verdict::Failed(_)))
    }

    /// The closing line of a report.
    pub fn summary(&self) -> String {
        format!(
            "reap: {} removed ({} freed), {} kept",
            self.removed(),
            super::disk_floor::human(self.freed()),
            self.entries.len() - self.removed()
        )
    }
}

/// What a pass asks of the reaper.
pub struct Request<'a> {
    /// A checkout of the map's repository.
    pub repo_dir: &'a Path,
    pub slug: &'a str,
    /// Tickets that read closed and have no running launch.
    pub reapable: &'a BTreeSet<String>,
    pub effects: super::Effects,
    /// A signal asked the pass to stop: the rest is `deferred`.
    pub interrupted: &'a dyn Fn() -> bool,
    /// Where `removed.jsonl` and `removing.jsonl` live.
    pub sweep_dir: &'a Path,
    /// Where `reap.lock` lives (`<state>/orchestrator`).
    pub lock_dir: &'a Path,
    /// The hourly sweep is running: keep everything.
    pub sweep_running: bool,
    pub max_removals: usize,
}

/// `~/.claude/worktree-sweep`, sweep.py's state directory.
pub fn default_sweep_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".claude/worktree-sweep"))
}

/// The canonical spelling of `path`, or `path` itself when it is gone.
pub(crate) fn canonical(path: &Path) -> PathBuf {
    real(path)
}

pub(crate) fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `path` canonicalized through its longest existing ancestor, the rest
/// appended as written: a process cwd that is gone, or not readable, still
/// gets the canonical spelling of where it was (Windows `\\?\` and long
/// names, macOS `/private`), so it compares with a canonical root.
fn real_through_ancestor(path: &Path) -> PathBuf {
    let mut tail = Vec::new();
    let mut base = path;
    loop {
        if let Ok(found) = std::fs::canonicalize(base) {
            return tail.iter().rev().fold(found, |acc, part| acc.join(part));
        }
        match (base.parent(), base.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_owned());
                base = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

pub(crate) fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

/// One O_APPEND write of one line, as sweep.py's `_append_line`.
pub(crate) fn append(file: &Path, record: &serde_json::Value) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut handle = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    handle.write_all(format!("{record}\n").as_bytes())
}

/// Process ids with a working directory under `root`, from one `lsof`:
/// `Ok(vec![])` when none, `Err` when lsof could not tell.
pub(crate) fn busy_pids(runner: &dyn Runner, cwd: &Path) -> Result<Vec<(u32, PathBuf)>, String> {
    let answer = runner
        .run("lsof", &["-a", "-d", "cwd", "-Fpn"], cwd, PROBE_WALL)
        .map_err(|cause| format!("lsof: {cause}"))?;
    // Exit 1 with nothing on either stream is lsof's "found none".
    let none = answer.code == 1 && answer.stdout.is_empty() && answer.stderr.trim().is_empty();
    if answer.code > 1 || (answer.code == 1 && !none) {
        return Err(format!("lsof exit {}", answer.code));
    }
    let mut found = Vec::new();
    let mut pid = None;
    for line in answer.stdout.lines() {
        if let Some(pid_text) = line.strip_prefix('p') {
            pid = pid_text.parse::<u32>().ok();
        } else if let (Some(path), Some(pid)) = (line.strip_prefix('n'), pid) {
            found.push((pid, PathBuf::from(path)));
        }
    }
    Ok(found)
}

/// The first process whose working directory is under `path`. Both sides
/// are canonicalized (the cwd through its longest existing ancestor), and
/// the raw paths are compared too.
pub(crate) fn inside(table: &[(u32, PathBuf)], path: &Path) -> Option<u32> {
    let root = real(path);
    table
        .iter()
        .find(|(_, cwd)| real_through_ancestor(cwd).starts_with(&root) || cwd.starts_with(path))
        .map(|(pid, _)| *pid)
}

/// One entry per worktree of `mine`, all kept for the same reason.
fn kept_all(mine: &[(String, Worktree)], verdict: fn(String) -> Verdict, why: &str) -> Vec<Entry> {
    mine.iter()
        .map(|(branch, wt)| Entry {
            branch: branch.clone(),
            path: wt.path.clone(),
            verdict: verdict(why.to_string()),
        })
        .collect()
}

/// The listed worktrees on a ticket branch of `slug`, the primary checkout
/// (listed first) left out, in listing order: each ticket id, its branch name
/// without `refs/heads/`, and the worktree.
fn owned_by<'a>(
    listed: &'a [Worktree],
    slug: &str,
) -> impl Iterator<Item = (&'a str, &'a str, &'a Worktree)> {
    let prefix = format!("refs/heads/prog/{slug}/");
    listed.iter().skip(1).filter_map(move |wt| {
        let full = wt.branch.as_deref()?;
        let id = full.strip_prefix(&prefix)?;
        Some((id, full.strip_prefix("refs/heads/")?, wt))
    })
}

/// For a map whose launches probe failed (t50): every closed ticket's
/// worktree is kept with the gate `why` (`launches timed out`), so the
/// report shows what was skipped instead of `0 kept`. Removes nothing.
pub fn kept_unprobed(
    runner: &dyn Runner,
    repo_dir: &Path,
    slug: &str,
    closed: &BTreeSet<String>,
    why: &str,
) -> Result<Vec<Entry>, String> {
    let out = git(
        runner,
        repo_dir,
        &["worktree", "list", "--porcelain"],
        PROBE_WALL,
    )?;
    if out.code != 0 {
        return Err(format!("git worktree list exit {}", out.code));
    }
    let listed = parse_worktrees(&out.stdout);
    Ok(owned_by(&listed, slug)
        .filter(|(id, _, _)| closed.contains(*id))
        .map(|(_, branch, wt)| Entry {
            branch: branch.to_string(),
            path: wt.path.clone(),
            verdict: Verdict::Kept(why.to_string()),
        })
        .collect())
}

/// Removes the closed tickets' worktrees that pass every gate.
pub fn reap(request: &Request<'_>, runner: &dyn Runner) -> Reaped {
    let mut reaped = Reaped::default();
    let listed = match git(
        runner,
        request.repo_dir,
        &["worktree", "list", "--porcelain"],
        PROBE_WALL,
    ) {
        Ok(out) if out.code == 0 => parse_worktrees(&out.stdout),
        Ok(out) => {
            reaped.note = Some(format!("UNKNOWN: git worktree list exit {}", out.code));
            return reaped;
        }
        Err(cause) => {
            reaped.note = Some(format!("UNKNOWN: {cause}"));
            return reaped;
        }
    };
    let mine: Vec<(String, Worktree)> = owned_by(&listed, request.slug)
        .filter(|(id, _, _)| request.reapable.contains(*id))
        .map(|(_, branch, wt)| (branch.to_string(), wt.clone()))
        .collect();
    if mine.is_empty() {
        return reaped;
    }
    if request.sweep_running {
        reaped.entries = kept_all(&mine, Verdict::Kept, "sweep running");
        return reaped;
    }
    let _lock = match request.effects {
        Effects::DryRun => None,
        Effects::Write => {
            let path = request.lock_dir.join("reap.lock");
            if let Err(cause) = std::fs::create_dir_all(request.lock_dir) {
                reaped.note = Some(format!("UNKNOWN: {}: {cause}", request.lock_dir.display()));
                return reaped;
            }
            match greenlift_core::procs::LockFile::try_acquire_private(&path) {
                Ok(Some(lock)) => Some(lock),
                Ok(None) => {
                    reaped.note = Some("reap busy".into());
                    return reaped;
                }
                Err(cause) => {
                    reaped.note = Some(format!("UNKNOWN: reap.lock: {cause}"));
                    return reaped;
                }
            }
        }
    };
    match runner.fetch(&["fetch", "origin"], request.repo_dir, FETCH_WALL) {
        Ok(out) if out.code == 0 => {}
        Err(ReadFailure::Interrupted) => {
            reaped.entries = kept_all(&mine, |_| Verdict::Deferred, "");
            return reaped;
        }
        Ok(_) | Err(ReadFailure::Failed(_) | ReadFailure::Unstarted(_)) => {
            reaped.entries = kept_all(&mine, Verdict::Unknown, "fetch failed");
            return reaped;
        }
    }
    let base = base_of(runner, request.repo_dir);
    let table = match busy_pids(runner, request.repo_dir) {
        Ok(table) => table,
        Err(why) => {
            reaped.entries = kept_all(&mine, Verdict::Unknown, &why);
            return reaped;
        }
    };
    let mut removals = 0;
    for (branch, wt) in mine {
        let full = !give_back::shrunk(&wt.path);
        let verdict = if (request.interrupted)() {
            Verdict::Deferred
        } else {
            decide(request, runner, &wt, &base, &table, removals)
        };
        if full {
            reaped.measures.extend(footprint(&branch, &verdict));
        }
        if matches!(
            verdict,
            Verdict::Removed(_) | Verdict::Would(_) | Verdict::Failed(_)
        ) {
            removals += 1;
        }
        reaped.entries.push(Entry {
            branch,
            path: wt.path.clone(),
            verdict,
        });
    }
    reaped
}

/// The footprint measure of a removed worktree (f200); the caller passes
/// only a worktree that was full, never one given back.
fn footprint(branch: &str, verdict: &Verdict) -> Option<super::worktree_budget::NewMeasure> {
    match verdict {
        Verdict::Removed(bytes) => Some(super::worktree_budget::NewMeasure {
            source: super::worktree_budget::MeasureSource::Reap(branch.to_string()),
            bytes: *bytes,
        }),
        Verdict::Would(_)
        | Verdict::Kept(_)
        | Verdict::Dirty(_)
        | Verdict::Unknown(_)
        | Verdict::Failed(_)
        | Verdict::Deferred => None,
    }
}

/// The gates every removal pass shares: not locked, not prunable, not opted
/// out, its own top level, a clean tree, no process inside. `Some` keeps it.
pub(crate) fn common_gates(
    runner: &dyn Runner,
    wt: &Worktree,
    table: &[(u32, PathBuf)],
) -> Option<Verdict> {
    common_gates_skipping(runner, wt, table, generated_path)
}

/// [`common_gates`] with the untracked paths `leave_out` names left out of the
/// dirt; the caller deletes them before the removal.
pub(crate) fn common_gates_skipping(
    runner: &dyn Runner,
    wt: &Worktree,
    table: &[(u32, PathBuf)],
    leave_out: fn(&str) -> bool,
) -> Option<Verdict> {
    let kept = |gate: Gate| match gate {
        Gate::Pass => None,
        Gate::Keep(why) => Some(Verdict::Kept(why)),
        Gate::Unknown(why) => Some(Verdict::Unknown(why)),
    };
    if wt.locked {
        return Some(Verdict::Kept("locked".into()));
    }
    if wt.prunable || !wt.path.exists() {
        return Some(Verdict::Kept("prunable".into()));
    }
    if wt.path.join(".no-sweep").exists() {
        return Some(Verdict::Kept("opted out (.no-sweep)".into()));
    }
    if !owns_toplevel(runner, wt) {
        return Some(Verdict::Kept("not its own top level".into()));
    }
    kept(local_gates_skipping(runner, wt, table, leave_out))
}

fn decide(
    request: &Request<'_>,
    runner: &dyn Runner,
    wt: &Worktree,
    base: &str,
    table: &[(u32, PathBuf)],
    removals_so_far: usize,
) -> Verdict {
    let kept = |gate: Gate| match gate {
        Gate::Pass => None,
        Gate::Keep(why) => Some(Verdict::Kept(why)),
        Gate::Unknown(why) => Some(Verdict::Unknown(why)),
    };
    if let Some(verdict) = common_gates(runner, wt, table) {
        return verdict;
    }
    if let Some(verdict) = kept(content_gate(runner, wt, base)) {
        return verdict;
    }
    if removals_so_far >= request.max_removals {
        return Verdict::Deferred;
    }
    let bytes = greenlift_core::disk::tree_bytes(&wt.path);
    if request.effects == Effects::DryRun {
        return Verdict::Would(bytes);
    }
    // A fresh look right before the removal; a probe that cannot answer
    // here keeps the worktree, as it does at the first look.
    let fresh = match busy_pids(runner, &wt.path) {
        Ok(fresh) => fresh,
        Err(why) => return Verdict::Unknown(why),
    };
    if let Some(verdict) = kept(local_gates(runner, wt, &fresh)) {
        return verdict;
    }
    remove(request, runner, wt, bytes)
}

/// Who a removal is recorded for in `removed.jsonl`.
pub(crate) struct Removal<'a> {
    pub repo_dir: &'a Path,
    pub sweep_dir: &'a Path,
    pub slug: &'a str,
    pub by: &'a str,
    /// Whether a deferred signal came: no removal is committed after one.
    pub interrupted: &'a dyn Fn() -> bool,
}

fn remove(request: &Request<'_>, runner: &dyn Runner, wt: &Worktree, bytes: u64) -> Verdict {
    let who = Removal {
        repo_dir: request.repo_dir,
        sweep_dir: request.sweep_dir,
        slug: request.slug,
        by: "greenlift",
        interrupted: request.interrupted,
    };
    remove_recorded(&who, runner, wt, bytes)
}

pub(crate) fn remove_recorded(
    request: &Removal<'_>,
    runner: &dyn Runner,
    wt: &Worktree,
    bytes: u64,
) -> Verdict {
    let path = real(&wt.path);
    let primary = real(request.repo_dir);
    let head = git(runner, &wt.path, &["rev-parse", "HEAD"], PROBE_WALL)
        .ok()
        .map(|out| out.stdout.trim().to_string())
        .unwrap_or_default();
    // The last look for a signal: the first journal write commits the
    // removal, which is then finished.
    if (request.interrupted)() {
        return Verdict::Deferred;
    }
    let ticket = wt
        .branch
        .as_deref()
        .and_then(|branch| branch.rsplit('/').next())
        .unwrap_or_default();
    // sweep.py's order: removed.jsonl, then removing.jsonl, then git.
    let removed = json!({
        "path": path, "primary": primary, "time": now_secs(),
        "branch": wt.branch, "ticket": ticket, "programme": request.slug, "by": request.by,
    });
    if append(&request.sweep_dir.join("removed.jsonl"), &removed).is_err() {
        return Verdict::Failed("could not record the removal in removed.jsonl".into());
    }
    let attempt = json!({"path": path, "primary": primary, "head": head, "time": now_secs()});
    let removing = request.sweep_dir.join("removing.jsonl");
    if append(&removing, &attempt).is_err() {
        return Verdict::Failed("could not record the removal in removing.jsonl".into());
    }
    let cleared = || {
        let line = json!({"path": path, "cleared": true, "time": now_secs()});
        if let Err(cause) = append(&removing, &line) {
            say(format_args!("{}", clear_failed_line(&path, &cause)));
        }
    };
    // A failed watch-del is ignored, as sweep.py ignores it (it logs only).
    let watch_del = runner.run(
        "watchman",
        &["watch-del", &path.to_string_lossy()],
        request.repo_dir,
        Duration::from_secs(30),
    );
    drop(watch_del);
    match git(
        runner,
        request.repo_dir,
        &["worktree", "remove", &wt.path.to_string_lossy()],
        REMOVE_WALL,
    ) {
        Ok(out) if out.code == 0 => Verdict::Removed(bytes),
        Ok(out) => {
            cleared();
            let first = out.stderr.lines().next().unwrap_or("").trim().to_string();
            Verdict::Failed(format!("git worktree remove exit {}: {first}", out.code))
        }
        Err(cause) => {
            cleared();
            Verdict::Failed(cause)
        }
    }
}

/// The line said when a removal that failed stays recorded as under way.
fn clear_failed_line(path: &Path, cause: &dyn std::fmt::Display) -> String {
    format!(
        "greenlift: reap: could not clear the attempt on {}: {cause}",
        shown_path(path)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clear_failure_line_escapes_control_characters_in_its_path() {
        assert_eq!(
            clear_failed_line(Path::new("/r/a\nb\rc\u{1b}d"), &"denied"),
            r"greenlift: reap: could not clear the attempt on /r/a\nb\rc\u{1b}d: denied"
        );
        assert_eq!(
            clear_failed_line(Path::new(r#"/r/my dir/é 'q' "d" \x"#), &"denied"),
            r#"greenlift: reap: could not clear the attempt on /r/my dir/é 'q' "d" \x: denied"#
        );
    }

    #[test]
    fn a_program_that_cannot_start_is_said_as_a_sentence() {
        let missing = "greenlift-no-such-program";
        let cwd = std::env::temp_dir();
        let wall = std::time::Duration::from_secs(5);
        let run = Real.run(missing, &[], &cwd, wall).err().expect("no run");
        assert!(run.starts_with("spawn: "), "{run}");
        match Real.read(missing, &[], &cwd, wall).err().expect("no read") {
            ReadFailure::Unstarted(why) => assert!(why.starts_with("spawn: "), "{why}"),
            ReadFailure::Failed(why) => panic!("nothing was spawned: {why}"),
            ReadFailure::Interrupted => panic!("no signal was sent"),
        }
    }

    #[test]
    fn a_read_that_a_group_wide_signal_ended_is_interrupted_and_not_failed() {
        for ended in [Ended::Signalled, Ended::Exited(130), Ended::Cancelled] {
            let read = read_code(ended, Some(Interrupt::Term));
            assert_eq!(read, Err(ReadFailure::Interrupted));
        }
        assert_eq!(read_code(Ended::Exited(0), Some(Interrupt::Int)), Ok(0));
        assert_eq!(read_code(Ended::Exited(1), None), Ok(1));
        let died = read_code(Ended::Signalled, None);
        assert!(matches!(died, Err(ReadFailure::Failed(_))), "{died:?}");
    }

    pub(super) fn sh(dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// An origin, a clone on `main` holding one commit, and a sweep dir.
    pub(super) struct World {
        pub(super) root: PathBuf,
        pub(super) clone: PathBuf,
        sweep: PathBuf,
        pub(super) lock: PathBuf,
    }

    pub(super) fn world(name: &str) -> World {
        let root = real(
            &std::env::temp_dir().join(format!("greenlift-reap-{name}-{}", std::process::id())),
        );
        let _ = std::fs::remove_dir_all(&root); // a fresh scratch: absence is fine
        std::fs::create_dir_all(&root).expect("root");
        let origin = root.join("origin.git");
        let clone = root.join("clone");
        sh(&root, &["init", "--bare", "-b", "main", "origin.git"]);
        sh(&root, &["clone", origin.to_str().expect("utf8"), "clone"]);
        sh(&clone, &["checkout", "-B", "main"]);
        std::fs::write(clone.join("a.txt"), "a\n").expect("write");
        sh(&clone, &["add", "a.txt"]);
        sh(&clone, &["commit", "-m", "a"]);
        sh(&clone, &["push", "-u", "origin", "main"]);
        sh(&clone, &["remote", "set-head", "origin", "main"]);
        World {
            sweep: root.join("sweep"),
            lock: root.join("lock"),
            root,
            clone,
        }
    }

    impl World {
        /// A worktree on `prog/p/<id>` at origin/main.
        pub(super) fn worktree(&self, id: &str) -> PathBuf {
            let path = self.root.join(format!("wt-{id}"));
            sh(
                &self.clone,
                &[
                    "worktree",
                    "add",
                    "--no-track",
                    "-b",
                    &format!("prog/p/{id}"),
                    path.to_str().expect("utf8"),
                    "origin/main",
                ],
            );
            real(&path)
        }

        fn request<'a>(&'a self, reapable: &'a BTreeSet<String>, effects: Effects) -> Request<'a> {
            Request {
                repo_dir: &self.clone,
                slug: "p",
                reapable,
                effects,
                interrupted: &|| false,
                sweep_dir: &self.sweep,
                lock_dir: &self.lock,
                sweep_running: false,
                max_removals: MAX_REMOVALS,
            }
        }

        fn log(&self, name: &str) -> String {
            std::fs::read_to_string(self.sweep.join(name)).unwrap_or_default()
        }
    }

    pub(super) fn ids(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|id| (*id).to_string()).collect()
    }

    /// The real git, with the other probes stubbed.
    #[derive(Default)]
    pub(super) struct Stub {
        lsof: Option<Result<(i32, String, String), String>>,
        fail_remove: bool,
    }

    impl Runner for Stub {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            cwd: &Path,
            wall: Duration,
        ) -> Result<Out, String> {
            if program == "lsof" {
                return match &self.lsof {
                    Some(Ok((code, stdout, stderr))) => Ok(Out {
                        code: *code,
                        stdout: stdout.clone(),
                        stderr: stderr.clone(),
                    }),
                    Some(Err(e)) => Err(e.clone()),
                    None => Ok(Out {
                        code: 1,
                        stdout: String::new(),
                        stderr: String::new(),
                    }),
                };
            }
            if program == "watchman" {
                return Err("no watchman".into());
            }
            if self.fail_remove && args.starts_with(&["worktree", "remove"]) {
                return Ok(Out {
                    code: 1,
                    stdout: String::new(),
                    stderr: "refused\n".into(),
                });
            }
            Real.run(program, args, cwd, wall)
        }
    }

    #[test]
    fn owned_by_yields_this_slugs_linked_ticket_worktrees_in_listing_order() {
        let listed = parse_worktrees(
            "worktree /primary\nbranch refs/heads/prog/pp/t0\n\n\
             worktree /second\nbranch refs/heads/prog/pp/t2\n\n\
             worktree /detached\ndetached\n\n\
             worktree /other\nbranch refs/heads/prog/q/t3\n\n\
             worktree /shorter\nbranch refs/heads/prog/p/t4\n\n\
             worktree /first\nbranch refs/heads/prog/pp/t1\n",
        );
        let owned: Vec<_> = owned_by(&listed, "pp")
            .map(|(id, branch, wt)| (id, branch, wt.path.as_path()))
            .collect();
        assert_eq!(
            owned,
            vec![
                ("t2", "prog/pp/t2", Path::new("/second")),
                ("t1", "prog/pp/t1", Path::new("/first")),
            ]
        );
    }

    #[test]
    fn a_gone_cwd_takes_the_canonical_spelling_of_its_existing_ancestor() {
        let fixture = world("ancestor");
        let path = fixture.worktree("t1");
        let gone = path.join("gone/deeper");
        assert_eq!(
            real_through_ancestor(&gone),
            real(&path).join("gone").join("deeper")
        );
        assert_eq!(inside(&[(7, gone)], &path), Some(7));
    }

    fn only(reaped: &Reaped) -> &Verdict {
        assert_eq!(reaped.entries.len(), 1, "{:?}", reaped.entries);
        &reaped.entries[0].verdict
    }

    #[test]
    fn a_removed_worktree_is_measured_unless_it_was_given_back() {
        let fixture = world("measured");
        let whole = fixture.worktree("t1");
        std::fs::write(whole.join("big.bin"), vec![0u8; 8192]).expect("write");
        sh(&whole, &["add", "big.bin"]);
        sh(&whole, &["commit", "-m", "big"]);
        sh(&whole, &["push", "origin", "HEAD:main"]);
        let given = fixture.worktree("t2");
        let text = std::fs::read_to_string(given.join(".git")).expect(".git file");
        let git_dir = PathBuf::from(text.trim().trim_start_matches("gitdir:").trim());
        std::fs::write(git_dir.join("greenlift-gave-back"), "x\n").expect("marker");
        let reaped = reap(
            &fixture.request(&ids(&["t1", "t2"]), Effects::Write),
            &Stub::default(),
        );
        assert_eq!(reaped.removed(), 2, "{:?}", reaped.entries);
        assert_eq!(reaped.measures.len(), 1, "{:?}", reaped.measures);
        assert_eq!(reaped.measures[0].source.key(), "reap:prog/p/t1");
        assert!(reaped.measures[0].bytes >= 8192);
    }

    #[test]
    fn a_merged_clean_worktree_is_removed_and_recorded() {
        let fixture = world("merged");
        let path = fixture.worktree("t1");
        // The log records the canonical path (`\\?\` on Windows, /private on macOS).
        let expected = real(&path);
        let reaped = reap(
            &fixture.request(&ids(&["t1"]), Effects::Write),
            &Stub::default(),
        );
        assert!(
            matches!(only(&reaped), Verdict::Removed(_)),
            "{:?}",
            reaped.entries
        );
        assert!(!path.exists());
        let log = fixture.log("removed.jsonl");
        let record: serde_json::Value =
            serde_json::from_str(log.lines().next().expect("one record")).expect("json line");
        assert_eq!(
            record["path"].as_str().map(Path::new),
            Some(expected.as_path()),
            "{log}"
        );
        assert!(fixture
            .log("removed.jsonl")
            .contains("\"by\":\"greenlift\""));
        assert!(fixture.log("removed.jsonl").contains("\"ticket\":\"t1\""));
        assert!(fixture.log("removed.jsonl").contains("\"programme\":\"p\""));
        assert!(fixture.log("removing.jsonl").contains("\"head\""));
        assert_eq!(reaped.entries[0].branch, "prog/p/t1");
        assert!(reaped.summary().starts_with("reap: 1 removed ("));
    }

    #[test]
    fn a_squash_merged_branch_is_removed() {
        let fixture = world("squash");
        let path = fixture.worktree("t1");
        std::fs::write(path.join("b.txt"), "b\n").expect("write");
        sh(&path, &["add", "b.txt"]);
        sh(&path, &["commit", "-m", "work"]);
        // The same content reaches origin/main under another commit.
        std::fs::write(fixture.clone.join("b.txt"), "b\n").expect("write");
        sh(&fixture.clone, &["add", "b.txt"]);
        sh(&fixture.clone, &["commit", "-m", "squash"]);
        sh(&fixture.clone, &["push", "origin", "main"]);
        let reaped = reap(
            &fixture.request(&ids(&["t1"]), Effects::Write),
            &Stub::default(),
        );
        assert!(
            matches!(only(&reaped), Verdict::Removed(_)),
            "{:?}",
            reaped.entries
        );
        assert!(!path.exists());
    }

    #[test]
    fn an_unpushed_commit_keeps_the_worktree() {
        let fixture = world("unpushed");
        let path = fixture.worktree("t1");
        std::fs::write(path.join("c.txt"), "c\n").expect("write");
        sh(&path, &["add", "c.txt"]);
        sh(&path, &["commit", "-m", "mine"]);
        let reaped = reap(
            &fixture.request(&ids(&["t1"]), Effects::Write),
            &Stub::default(),
        );
        assert!(
            matches!(only(&reaped), Verdict::Kept(why) if why.contains("not on origin/main")),
            "{:?}",
            reaped.entries
        );
        assert!(path.exists());
        assert!(fixture.log("removed.jsonl").is_empty());
    }

    #[test]
    fn a_dirty_tree_and_an_untracked_file_each_keep_it() {
        let fixture = world("dirty");
        let path = fixture.worktree("t1");
        std::fs::write(path.join("untracked.txt"), "x").expect("write");
        let reaped = reap(
            &fixture.request(&ids(&["t1"]), Effects::Write),
            &Stub::default(),
        );
        assert!(matches!(only(&reaped), Verdict::Kept(why) if why == "dirty: 1 change(s)"));
        std::fs::remove_file(path.join("untracked.txt")).expect("rm");
        std::fs::write(path.join("a.txt"), "changed\n").expect("write");
        let reaped = reap(
            &fixture.request(&ids(&["t1"]), Effects::Write),
            &Stub::default(),
        );
        assert!(matches!(only(&reaped), Verdict::Kept(why) if why.starts_with("dirty")));
        assert!(path.exists());
    }

    /// [`Stub`], counting the `git fetch` that go through [`Runner::fetch`]
    /// and those that reach `read` alone.
    #[derive(Default)]
    struct Routed {
        stub: Stub,
        fetched: std::cell::Cell<u32>,
        read_fetches: std::cell::Cell<u32>,
    }

    impl Runner for Routed {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            cwd: &Path,
            wall: Duration,
        ) -> Result<Out, String> {
            self.stub.run(program, args, cwd, wall)
        }

        fn read(
            &self,
            program: &str,
            args: &[&str],
            cwd: &Path,
            wall: Duration,
        ) -> Result<Out, ReadFailure> {
            if args.first() == Some(&"fetch") {
                self.read_fetches.set(self.read_fetches.get() + 1);
            }
            self.stub.read(program, args, cwd, wall)
        }

        fn fetch(&self, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, ReadFailure> {
            self.fetched.set(self.fetched.get() + 1);
            self.read("git", args, cwd, wall)
        }
    }

    #[test]
    fn the_fetch_goes_through_the_lock_sweep() {
        let fixture = world("routed");
        fixture.worktree("t1");
        let routed = Routed::default();
        let _ = reap(&fixture.request(&ids(&["t1"]), Effects::Write), &routed);
        assert_eq!(routed.fetched.get(), 1);
        assert_eq!(routed.read_fetches.get(), 1, "only the fetch's own read");
    }

    #[test]
    fn a_fetch_failure_is_unknown_and_removes_nothing() {
        let fixture = world("fetch");
        let path = fixture.worktree("t1");
        sh(
            &fixture.clone,
            &["remote", "set-url", "origin", "/nonexistent/origin.git"],
        );
        let reaped = reap(
            &fixture.request(&ids(&["t1"]), Effects::Write),
            &Stub::default(),
        );
        assert!(matches!(only(&reaped), Verdict::Unknown(why) if why.contains("fetch failed")));
        assert!(reaped.troubled());
        assert!(path.exists());
    }

    #[test]
    fn a_process_in_the_worktree_keeps_it_and_a_lsof_failure_is_unknown() {
        let fixture = world("lsof");
        let path = fixture.worktree("t1");
        let inside = Stub {
            lsof: Some(Ok((
                0,
                format!("p4242\nn{}/src\n", path.display()),
                String::new(),
            ))),
            ..Stub::default()
        };
        let reaped = reap(&fixture.request(&ids(&["t1"]), Effects::Write), &inside);
        assert!(matches!(only(&reaped), Verdict::Kept(why) if why == "in use by pid 4242"));
        for lsof in [
            Some(Err("timed out".to_string())),
            Some(Ok((2, String::new(), "boom".to_string()))),
            Some(Ok((1, String::new(), "warning".to_string()))),
        ] {
            let broken = Stub {
                lsof,
                ..Stub::default()
            };
            let reaped = reap(&fixture.request(&ids(&["t1"]), Effects::Write), &broken);
            assert!(matches!(only(&reaped), Verdict::Unknown(why) if why.contains("lsof")));
        }
        assert!(path.exists());
    }

    #[test]
    fn open_tickets_locks_and_opt_outs_keep_theirs() {
        let fixture = world("kept");
        let open = fixture.worktree("t1");
        let optout = fixture.worktree("t2");
        std::fs::write(optout.join(".no-sweep"), "").expect("write");
        let locked = fixture.worktree("t3");
        sh(
            &fixture.clone,
            &["worktree", "lock", locked.to_str().expect("utf8")],
        );
        // t1 is not reapable (open or running): not even listed.
        let reaped = reap(
            &fixture.request(&ids(&["t2", "t3"]), Effects::Write),
            &Stub::default(),
        );
        assert_eq!(reaped.entries.len(), 2);
        let why = |branch: &str| match &reaped
            .entries
            .iter()
            .find(|e| e.branch == branch)
            .expect("entry")
            .verdict
        {
            Verdict::Kept(why) => why.clone(),
            other => panic!("{other:?}"),
        };
        assert!(why("prog/p/t2").contains(".no-sweep"));
        assert_eq!(why("prog/p/t3"), "locked");
        assert!(open.exists() && optout.exists() && locked.exists());
    }

    #[test]
    fn a_dry_run_writes_nothing_and_says_would() {
        let fixture = world("dry");
        let path = fixture.worktree("t1");
        let reaped = reap(
            &fixture.request(&ids(&["t1"]), Effects::DryRun),
            &Stub::default(),
        );
        assert!(matches!(only(&reaped), Verdict::Would(_)));
        assert!(reaped.entries[0].lines()[0].starts_with("would remove prog/p/t1 "));
        assert!(path.exists());
        assert!(
            fixture.log("removed.jsonl").is_empty() && fixture.log("removing.jsonl").is_empty()
        );
        assert!(!fixture.lock.join("reap.lock").exists());
    }

    #[test]
    fn a_refused_removal_writes_a_cleared_line_and_keeps_the_worktree() {
        let fixture = world("refused");
        let path = fixture.worktree("t1");
        let stub = Stub {
            fail_remove: true,
            ..Stub::default()
        };
        let reaped = reap(&fixture.request(&ids(&["t1"]), Effects::Write), &stub);
        assert!(matches!(only(&reaped), Verdict::Failed(why) if why.contains("refused")));
        assert!(path.exists());
        assert!(fixture.log("removing.jsonl").contains("\"cleared\":true"));
    }

    #[test]
    fn a_held_lock_skips_and_a_running_sweep_keeps_everything() {
        let fixture = world("lock");
        fixture.worktree("t1");
        std::fs::create_dir_all(&fixture.lock).expect("dir");
        let _held =
            greenlift_core::procs::LockFile::try_acquire_private(&fixture.lock.join("reap.lock"))
                .expect("lock")
                .expect("free");
        let reaped = reap(
            &fixture.request(&ids(&["t1"]), Effects::Write),
            &Stub::default(),
        );
        assert_eq!(reaped.note.as_deref(), Some("reap busy"));
        let one = ids(&["t1"]);
        let mut request = fixture.request(&one, Effects::Write);
        request.sweep_running = true;
        let reaped = reap(&request, &Stub::default());
        assert!(matches!(only(&reaped), Verdict::Kept(why) if why == "sweep running"));
    }

    #[test]
    fn removals_per_pass_are_capped() {
        let fixture = world("cap");
        for n in 0..3 {
            fixture.worktree(&format!("t{n}"));
        }
        let three = ids(&["t0", "t1", "t2"]);
        let mut request = fixture.request(&three, Effects::Write);
        request.max_removals = 2;
        let reaped = reap(&request, &Stub::default());
        let removed = reaped
            .entries
            .iter()
            .filter(|e| matches!(e.verdict, Verdict::Removed(_)))
            .count();
        let deferred = reaped
            .entries
            .iter()
            .filter(|e| e.verdict == Verdict::Deferred)
            .count();
        assert_eq!((removed, deferred), (2, 1));
    }

    #[test]
    fn a_skipped_map_keeps_each_closed_worktree_with_its_gate() {
        let fixture = world("unprobed");
        let closed_path = fixture.worktree("t1");
        let open_path = fixture.worktree("t2");
        let entries = kept_unprobed(
            &Real,
            &fixture.clone,
            "p",
            &ids(&["t1"]),
            "launches timed out",
        )
        .expect("the worktree list runs");
        // `git worktree list` and the fixture spell the path differently on
        // Windows (`\\?\` verbatim, backslashes), so compare canonical paths.
        let [entry] = entries.as_slice() else {
            panic!("one kept entry, got {entries:?}");
        };
        assert_eq!(entry.branch, "prog/p/t1");
        assert_eq!(entry.verdict, Verdict::Kept("launches timed out".into()));
        assert_eq!(
            canonical(&entry.path),
            canonical(&closed_path),
            "the open ticket t2 at {} is not reapable",
            open_path.display()
        );
        assert!(closed_path.exists());
        assert!(fixture.log("removed.jsonl").is_empty());
    }

    /// Answers the first lsof call with none and every later one with a failure.
    struct LsofFailsSecond {
        calls: std::cell::Cell<u32>,
    }

    impl Runner for LsofFailsSecond {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            cwd: &Path,
            wall: Duration,
        ) -> Result<Out, String> {
            if program == "lsof" {
                self.calls.set(self.calls.get() + 1);
                return if self.calls.get() == 1 {
                    Ok(Out {
                        code: 1,
                        stdout: String::new(),
                        stderr: String::new(),
                    })
                } else {
                    Err("timed out".into())
                };
            }
            Stub::default().run(program, args, cwd, wall)
        }
    }

    #[test]
    fn an_lsof_failure_at_the_last_look_keeps_the_worktree_and_records_nothing() {
        let fixture = world("lsof-second");
        let path = fixture.worktree("t1");
        let flaky = LsofFailsSecond {
            calls: std::cell::Cell::new(0),
        };
        let reaped = reap(&fixture.request(&ids(&["t1"]), Effects::Write), &flaky);
        assert!(
            matches!(only(&reaped), Verdict::Unknown(why) if why.contains("lsof")),
            "{:?}",
            reaped.entries
        );
        assert!(path.exists());
        assert!(fixture.log("removed.jsonl").is_empty());
    }

    #[test]
    fn a_signal_defers_the_rest() {
        let fixture = world("signal");
        let path = fixture.worktree("t1");
        let one = ids(&["t1"]);
        let mut request = fixture.request(&one, Effects::Write);
        request.interrupted = &|| true;
        let reaped = reap(&request, &Stub::default());
        assert_eq!(only(&reaped), &Verdict::Deferred);
        assert!(path.exists());
    }

    /// Raises the flag while the removal's own `rev-parse HEAD` runs.
    struct SignalAtHead<'a>(&'a std::cell::Cell<bool>);

    impl Runner for SignalAtHead<'_> {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            cwd: &Path,
            wall: Duration,
        ) -> Result<Out, String> {
            if program == "git" && args == ["rev-parse", "HEAD"] {
                self.0.set(true);
            }
            Stub::default().run(program, args, cwd, wall)
        }
    }

    #[test]
    fn a_signal_during_the_removal_s_last_read_commits_nothing() {
        let fixture = world("signal-head");
        let path = fixture.worktree("t1");
        let one = ids(&["t1"]);
        let came = std::cell::Cell::new(false);
        let interrupted = || came.get();
        let mut request = fixture.request(&one, Effects::Write);
        request.interrupted = &interrupted;
        let reaped = reap(&request, &SignalAtHead(&came));
        assert!(came.get(), "the removal read HEAD");
        assert_eq!(only(&reaped), &Verdict::Deferred);
        assert!(path.exists());
        assert!(fixture.log("removed.jsonl").is_empty());
        assert!(fixture.log("removing.jsonl").is_empty());
    }

    #[test]
    fn a_line_written_here_loads_in_sweep_py() {
        let Some(script) = super::super::sweep_spawn::script() else {
            say(format_args!("not run: HOME is not set"));
            return;
        };
        if !script.is_file()
            || std::process::Command::new("python3")
                .arg("--version")
                .output()
                .is_err()
        {
            say(format_args!(
                "not run: python3 or {} is absent",
                script.display()
            ));
            return;
        }
        let fixture = world("sweeppy");
        let path = fixture.worktree("t1");
        reap(
            &fixture.request(&ids(&["t1"]), Effects::Write),
            &Stub::default(),
        );
        let program = "import importlib.util,sys,pathlib\n\
            spec=importlib.util.spec_from_file_location('sweep',sys.argv[1]);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)\n\
            m.REMOVED_FILE=pathlib.Path(sys.argv[2])/'removed.jsonl'\n\
            print(sorted(str(p) for p in m.read_removed()))";
        let out = std::process::Command::new("python3")
            .args(["-I", "-c", program])
            .arg(&script)
            .arg(&fixture.sweep)
            .output()
            .expect("python runs");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains(&path.to_string_lossy().to_string()),
            "{text} {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
