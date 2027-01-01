//! The lossless removal rule (follow-ups f206): a ticket worktree goes once
//! removing it loses nothing, whether or not its ticket is closed or its PR
//! merged.
//!
//! The gates, in order, each keeping the worktree when it fails and reading
//! UNKNOWN (also kept) when a probe cannot answer:
//!
//! 1. the shared gates of [`super::common_gates`]: not locked, `.no-sweep`
//!    absent, its own top level, a clean tree (untracked generated
//!    `AGENTS.md` / `CLAUDE.md` aside), no process inside;
//! 2. no Claude transcript for the path written within [`IDLE_SECS`];
//! 3. HEAD has not moved for [`IDLE_SECS`] (the reflog, as `sweep.py`);
//! 4. HEAD is reachable from `origin/<its own branch>` after one
//!    `git fetch --prune`.
//!
//! The caller leaves out tickets that run or hold a live claim. Before the
//! removal the ignored files that are not dependency or build directories
//! are copied to the keep dir, then the cheap gates run again, and
//! `git worktree remove` runs without `--force`. The local branch stays.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{
    busy_pids, common_gates_skipping, git, junk_path, now_secs, owned_by, parse_worktrees,
    remove_recorded, work_lines, Entry, ReadFailure, Reaped, Removal, Runner, Verdict, Worktree,
    FETCH_WALL, MAX_REMOVALS, PROBE_WALL,
};
use crate::programme::Effects;

/// How long HEAD and the session transcripts must have been still.
pub const IDLE_SECS: f64 = 30.0 * 60.0;
/// The ignored files copied out of one worktree stay under this many bytes.
pub const COPY_CAP: u64 = 256 * 1024 * 1024;
/// Ignored paths with one of these components are dependency or build output
/// and are not copied.
const SKIP: &[&str] = &[
    "node_modules",
    "target",
    ".venv",
    "dist",
    "build",
    ".next",
    "__pycache__",
];

/// What a pass asks of the rule.
pub struct Request<'a> {
    pub repo_dir: &'a Path,
    pub slug: &'a str,
    /// Tickets with no running launch and no live claim.
    pub candidates: &'a BTreeSet<String>,
    /// Candidates whose launch the pass read as ended: their session is over,
    /// so the transcript and HEAD-age gates are waived (f207).
    pub ended: &'a BTreeSet<String>,
    /// No event run of the programme has a live process: its fold worktrees
    /// (`prog/<slug>/<x>-fold[-n]`) are candidates, treated as ended (f207).
    pub events_idle: bool,
    pub effects: Effects,
    pub interrupted: &'a dyn Fn() -> bool,
    /// `removed.jsonl` and `removing.jsonl`.
    pub sweep_dir: &'a Path,
    /// `<state>/removed-files`.
    pub keep_dir: &'a Path,
    pub lock_dir: &'a Path,
    pub sweep_running: bool,
    /// `~/.claude/projects`, where a session's transcripts live.
    pub projects_dir: Option<&'a Path>,
    /// Seconds since the epoch.
    pub now: f64,
    /// Read again right before a removal: a claim taken since the pass began
    /// makes it false.
    pub still_candidate: &'a dyn Fn(&str) -> bool,
}

fn mtime(path: &Path) -> Option<f64> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_secs_f64())
}

/// HEAD's age gate: the private git dir's `logs/HEAD`, else `HEAD`.
fn head_idle(wt: &Worktree, now: f64) -> Option<Verdict> {
    let text = std::fs::read_to_string(wt.path.join(".git")).ok()?;
    let named = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    let git_dir = if Path::new(named).is_absolute() {
        PathBuf::from(named)
    } else {
        wt.path.join(named)
    };
    let moved = ["logs/HEAD", "HEAD"]
        .iter()
        .find_map(|name| mtime(&git_dir.join(name)));
    match moved {
        None => Some(Verdict::Unknown(
            "could not read the HEAD reflog age".into(),
        )),
        Some(at) if now - at < IDLE_SECS => Some(Verdict::Kept(format!(
            "HEAD moved {:.0} min ago (< {:.0} min)",
            (now - at) / 60.0,
            IDLE_SECS / 60.0
        ))),
        Some(_) => None,
    }
}

/// Claude Code keeps a project's transcripts under the path with every
/// non-alphanumeric character turned into `-`.
fn encoded(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

fn session_seen(request: &Request<'_>, wt: &Worktree) -> Option<Verdict> {
    let Some(root) = request.projects_dir else {
        return Some(Verdict::Unknown("no Claude projects directory".into()));
    };
    let name = encoded(&super::real(&wt.path));
    let listing = match std::fs::read_dir(root) {
        Ok(listing) => listing,
        // No project was ever recorded: no session was seen here.
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return None,
        Err(cause) => return Some(Verdict::Unknown(format!("{}: {cause}", root.display()))),
    };
    for project in listing.flatten() {
        // A session started in a subdirectory has a longer name.
        if !project.file_name().to_string_lossy().starts_with(&name) {
            continue;
        }
        let files = match std::fs::read_dir(project.path()) {
            Ok(files) => files,
            Err(cause) => {
                return Some(Verdict::Unknown(format!(
                    "{}: {cause}",
                    project.path().display()
                )))
            }
        };
        for file in files {
            let Ok(file) = file else {
                return Some(Verdict::Unknown("unreadable transcript entry".into()));
            };
            let Some(at) = mtime(&file.path()) else {
                return Some(Verdict::Unknown(format!(
                    "{}: no mtime",
                    file.path().display()
                )));
            };
            if request.now - at < IDLE_SECS {
                return Some(Verdict::Kept(
                    "a session was seen here within 30 min".into(),
                ));
            }
        }
    }
    None
}

fn head_of(runner: &dyn Runner, wt: &Worktree) -> Result<String, Verdict> {
    match git(runner, &wt.path, &["rev-parse", "HEAD"], PROBE_WALL) {
        Ok(out) if out.code == 0 => Ok(out.stdout.trim().to_string()),
        Ok(out) => Err(Verdict::Unknown(format!("git rev-parse exit {}", out.code))),
        Err(cause) => Err(Verdict::Unknown(cause)),
    }
}

/// HEAD is reachable from `origin/<branch>` as last fetched.
fn pushed(runner: &dyn Runner, wt: &Worktree, branch: &str) -> Option<Verdict> {
    let remote = format!("origin/{branch}");
    match git(
        runner,
        &wt.path,
        &["merge-base", "--is-ancestor", "HEAD", &remote],
        PROBE_WALL,
    ) {
        Ok(out) if out.code == 0 => None,
        Ok(out) if out.code == 1 => Some(Verdict::Kept(format!("HEAD not on {remote}"))),
        Ok(out) => Some(Verdict::Unknown(format!(
            "{remote} missing or unreadable (git merge-base exit {})",
            out.code
        ))),
        Err(cause) => Some(Verdict::Unknown(cause)),
    }
}

fn skipped(rel: &Path) -> bool {
    rel.components()
        .any(|part| SKIP.iter().any(|skip| part.as_os_str() == *skip))
}

/// The worktree's ignored files outside dependency and build directories,
/// with their size and mtime, so a second look shows what changed.
fn ignored_files(runner: &dyn Runner, wt: &Worktree) -> Result<Vec<(PathBuf, u64, f64)>, String> {
    let listed = git(
        runner,
        &wt.path,
        &[
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
        ],
        PROBE_WALL,
    )?;
    if listed.code != 0 {
        return Err(format!("git ls-files exit {}", listed.code));
    }
    if listed.stdout.contains('\u{fffd}') {
        return Err("an ignored file name is not valid UTF-8".into());
    }
    // Untracked root `AGENTS.md` / `CLAUDE.md` are dropped before the removal
    // (the gates ignore them as generated); a hand-written one is copied too.
    let agent_files = git(
        runner,
        &wt.path,
        &[
            "ls-files",
            "-z",
            "--others",
            "--exclude-standard",
            "--",
            "AGENTS.md",
            "CLAUDE.md",
        ],
        PROBE_WALL,
    )?;
    if agent_files.code != 0 {
        return Err(format!("git ls-files exit {}", agent_files.code));
    }
    let mut found = Vec::new();
    for name in listed
        .stdout
        .split('\0')
        .chain(agent_files.stdout.split('\0'))
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
    {
        let rel = PathBuf::from(name);
        if skipped(&rel) {
            continue;
        }
        match std::fs::symlink_metadata(wt.path.join(&rel)) {
            Ok(meta) => {
                let at = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0.0, |d| d.as_secs_f64());
                found.push((rel, meta.len(), at));
            }
            // Gone since the listing: nothing to keep.
            Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => {}
            Err(cause) => return Err(format!("{name}: {cause}")),
        }
    }
    Ok(found)
}

/// Copies the worktree's ignored, non-dependency files to `dest`, through a
/// `.partial` sibling renamed on success. `Err` keeps the worktree.
fn copy_ignored(
    runner: &dyn Runner,
    wt: &Worktree,
    dest: &Path,
) -> Result<Vec<(PathBuf, u64, f64)>, String> {
    let files = ignored_files(runner, wt)?;
    if files.is_empty() {
        return Ok(files);
    }
    let mut name = dest.as_os_str().to_owned();
    name.push(".partial");
    let partial = PathBuf::from(name);
    let _ = std::fs::remove_dir_all(&partial); // a leftover of an interrupted copy
    let copied = copy_into(&partial, wt, &files);
    if let Err(cause) = copied {
        let _ = std::fs::remove_dir_all(&partial); // a half copy is not kept
        return Err(cause);
    }
    // An earlier copy of the same head is set aside, never deleted first.
    if dest.exists() {
        let mut aside = dest.as_os_str().to_owned();
        aside.push(format!(".old-{}", now_secs() as u64));
        std::fs::rename(dest, PathBuf::from(aside))
            .map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    std::fs::rename(&partial, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok(files)
}

fn copy_into(partial: &Path, wt: &Worktree, files: &[(PathBuf, u64, f64)]) -> Result<(), String> {
    let mut total = 0u64;
    for (rel, _, _) in files {
        let from = wt.path.join(rel);
        let meta =
            std::fs::symlink_metadata(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        let to = partial.join(rel);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        if meta.file_type().is_symlink() {
            #[cfg(unix)]
            {
                let target = std::fs::read_link(&from).map_err(|e| e.to_string())?;
                std::os::unix::fs::symlink(target, &to).map_err(|e| e.to_string())?;
            }
            #[cfg(not(unix))]
            return Err(format!("{}: a symlink cannot be kept here", from.display()));
        } else if !meta.is_file() {
            return Err(format!("{}: not a regular file or symlink", from.display()));
        } else {
            total += meta.len();
            if total > COPY_CAP {
                return Err("ignored files over the size cap".into());
            }
            std::fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
        }
    }
    Ok(())
}

/// Deletes the untracked junk (generated `AGENTS.md` / `CLAUDE.md`, `.venv`,
/// `__pycache__`, watchman cookies; f209): the gates ignore it, and
/// `git worktree remove` refuses it.
fn drop_generated(runner: &dyn Runner, wt: &Worktree) {
    let Ok(out) = git(
        runner,
        &wt.path,
        &["status", "--porcelain", "--untracked-files=all"],
        PROBE_WALL,
    ) else {
        return;
    };
    for rel in out
        .stdout
        .lines()
        .filter_map(|line| line.strip_prefix("?? "))
    {
        if !junk_path(rel) {
            continue;
        }
        // The outermost junk directory goes whole, else the file.
        let mut root = PathBuf::new();
        for part in rel.split('/') {
            root.push(part);
            if junk_path(&root.to_string_lossy()) {
                break;
            }
        }
        let target = wt.path.join(&root);
        let _ = if target.is_dir() {
            std::fs::remove_dir_all(&target)
        } else {
            std::fs::remove_file(&target)
        }; // a refusal surfaces at the removal
    }
}

/// The keep dir, readable by its owner only: it holds `.env` files.
fn private_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(())
}

/// The gates that can change during the copy, looked at again: a claim or
/// launch taken since the pass began, a process, a dirty tree, HEAD, the
/// reflog age, and ignored files written after the copy.
fn cheap_recheck(
    request: &Request<'_>,
    runner: &dyn Runner,
    wt: &Worktree,
    branch: &str,
    head: &str,
    copied: &[(PathBuf, u64, f64)],
    over: bool,
) -> Option<Verdict> {
    let id = branch.rsplit('/').next().unwrap_or_default();
    let id = fold_ticket(request.slug, branch).unwrap_or(id);
    if !(request.still_candidate)(id) {
        return Some(Verdict::Kept("claimed during the pass".into()));
    }
    let fresh = match busy_pids(runner, &wt.path) {
        Ok(fresh) => fresh,
        Err(why) => return Some(Verdict::Unknown(why)),
    };
    if let Some(verdict) = common_gates_skipping(runner, wt, &fresh, junk_path) {
        return Some(verdict);
    }
    if !over {
        if let Some(verdict) = head_idle(wt, request.now) {
            return Some(verdict);
        }
    }
    match head_of(runner, wt) {
        Ok(now) if now == head => {}
        Ok(_) => return Some(Verdict::Kept("HEAD moved before the removal".into())),
        Err(verdict) => return Some(verdict),
    }
    match ignored_files(runner, wt) {
        Ok(again) if again == copied => None,
        Ok(_) => Some(Verdict::Kept(
            "ignored files changed during the copy".into(),
        )),
        Err(cause) => Some(Verdict::Unknown(cause)),
    }
}

/// The ticket of a programme's fold run branch, `prog/<slug>/<x>-fold` or
/// `-fold-<n>`: `<x>` without the 8-hex session part a drive's fold brief adds
/// (`<ticket>-<session8>-fold`). `None` for any other branch.
fn fold_ticket<'a>(slug: &str, branch: &'a str) -> Option<&'a str> {
    let rest = branch
        .strip_prefix("prog/")?
        .strip_prefix(slug)?
        .strip_prefix('/')?;
    let (stem, tail) = rest.rsplit_once("-fold")?;
    let numbered = tail
        .strip_prefix('-')
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if !(tail.is_empty() || numbered) {
        return None;
    }
    Some(match stem.rsplit_once('-') {
        Some((ticket, session))
            if session.len() == 8 && session.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            ticket
        }
        _ => stem,
    })
}

/// The remote-tracking base, `origin/HEAD`'s target, else `origin/main`.
fn base_ref(runner: &dyn Runner, repo: &Path) -> String {
    git(
        runner,
        repo,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
        PROBE_WALL,
    )
    .ok()
    .filter(|out| out.code == 0)
    .map(|out| out.stdout.trim().to_string())
    .filter(|name| name.starts_with("origin/"))
    .unwrap_or_else(|| "origin/main".into())
}

/// A fold's HEAD is also fine on the base: its PR merged and the branch went.
fn on_base(runner: &dyn Runner, wt: &Worktree, base: &str) -> bool {
    git(
        runner,
        &wt.path,
        &["merge-base", "--is-ancestor", "HEAD", base],
        PROBE_WALL,
    )
    .is_ok_and(|out| out.code == 0)
}

fn decide(
    request: &Request<'_>,
    runner: &dyn Runner,
    wt: &Worktree,
    branch: &str,
    table: &[(u32, PathBuf)],
    removals: usize,
) -> Verdict {
    let id = branch.rsplit('/').next().unwrap_or_default();
    // An ended ticket's edits are not lost to a sweep: the pass holds it (f209).
    if request.ended.contains(id) && !wt.locked && wt.path.exists() {
        match work_lines(runner, wt, junk_path) {
            Ok(0) => {}
            Ok(files) => return Verdict::Dirty(files),
            Err(why) => return Verdict::Unknown(why),
        }
    }
    if let Some(verdict) = common_gates_skipping(runner, wt, table, junk_path) {
        return verdict;
    }
    let fold_of = fold_ticket(request.slug, branch).filter(|_| request.events_idle);
    // The ticket a fold belongs to must not run or hold a claim.
    if fold_of.is_some_and(|ticket| !(request.still_candidate)(ticket)) {
        return Verdict::Kept("its ticket runs or is claimed".into());
    }
    let fold = fold_of.is_some();
    let over = fold || request.ended.contains(id);
    if !over {
        if let Some(verdict) = session_seen(request, wt) {
            return verdict;
        }
        if let Some(verdict) = head_idle(wt, request.now) {
            return verdict;
        }
    }
    let head = match head_of(runner, wt) {
        Ok(head) => head,
        Err(verdict) => return verdict,
    };
    if let Some(verdict) = pushed(runner, wt, branch) {
        let merged = fold && on_base(runner, wt, &base_ref(runner, request.repo_dir));
        if !merged {
            return verdict;
        }
    }
    if removals >= MAX_REMOVALS {
        return Verdict::Deferred;
    }
    let bytes = greenlift_core::disk::tree_bytes(&wt.path);
    if request.effects == Effects::DryRun {
        return Verdict::Would(bytes);
    }
    let name = format!(
        "{}-{}",
        branch.replace('/', "_"),
        head.chars().take(8).collect::<String>()
    );
    if let Err(cause) = private_dir(request.keep_dir) {
        return Verdict::Kept(format!("copy failed: {cause}"));
    }
    let copied = match copy_ignored(runner, wt, &request.keep_dir.join(name)) {
        Ok(copied) => copied,
        Err(cause) => return Verdict::Failed(format!("copy failed: {cause}")),
    };
    if let Some(verdict) = cheap_recheck(request, runner, wt, branch, &head, &copied, over) {
        return verdict;
    }
    drop_generated(runner, wt);
    let who = Removal {
        repo_dir: request.repo_dir,
        sweep_dir: request.sweep_dir,
        slug: request.slug,
        by: "greenlift-lossless",
        interrupted: request.interrupted,
    };
    remove_recorded(&who, runner, wt, bytes)
}

/// The candidates' worktrees of the programme, with their branch names.
fn select(request: &Request<'_>, listed: &[Worktree]) -> Vec<(String, Worktree)> {
    owned_by(listed, request.slug)
        .filter(|(id, branch, _)| {
            let fold = request.events_idle && fold_ticket(request.slug, branch).is_some();
            fold || request.candidates.contains(*id)
        })
        .map(|(_, branch, wt)| (branch.to_string(), wt.clone()))
        .collect()
}

/// The reap lock a live pass holds; `Err` is the note that ends the pass.
fn take_lock(request: &Request<'_>) -> Result<Option<greenlift_core::procs::LockFile>, String> {
    if request.effects == Effects::DryRun {
        return Ok(None);
    }
    std::fs::create_dir_all(request.lock_dir)
        .map_err(|cause| format!("UNKNOWN: {}: {cause}", request.lock_dir.display()))?;
    match greenlift_core::procs::LockFile::try_acquire_private(&request.lock_dir.join("reap.lock"))
    {
        Ok(Some(lock)) => Ok(Some(lock)),
        Ok(None) => Err("reap busy".into()),
        Err(cause) => Err(format!("UNKNOWN: reap.lock: {cause}")),
    }
}

/// Removes the candidates' worktrees that pass every gate.
pub fn lossless(request: &Request<'_>, runner: &dyn Runner) -> Reaped {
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
    let mine = select(request, &listed);
    if mine.is_empty() {
        return reaped;
    }
    let keep_all = |verdict: fn(String) -> Verdict, why: &str| -> Vec<Entry> {
        mine.iter()
            .map(|(branch, wt)| Entry {
                branch: branch.clone(),
                path: wt.path.clone(),
                verdict: verdict(why.to_string()),
            })
            .collect()
    };
    if request.sweep_running {
        reaped.entries = keep_all(Verdict::Kept, "sweep running");
        return reaped;
    }
    let _lock = match take_lock(request) {
        Ok(lock) => lock,
        Err(note) => {
            reaped.note = Some(note);
            return reaped;
        }
    };
    if request.effects == Effects::Write {
        match runner.fetch(
            &["fetch", "--prune", "origin"],
            request.repo_dir,
            FETCH_WALL,
        ) {
            Ok(out) if out.code == 0 => {}
            Ok(out) => {
                reaped.entries = keep_all(
                    Verdict::Unknown,
                    &format!("fetch failed: exit {}", out.code),
                );
                return reaped;
            }
            Err(ReadFailure::Interrupted) => {
                reaped.entries = keep_all(|_| Verdict::Deferred, "");
                return reaped;
            }
            Err(ReadFailure::Failed(cause) | ReadFailure::Unstarted(cause)) => {
                // The wording `git` gives its own failures.
                let cause = format!("git fetch: {cause}");
                reaped.entries = keep_all(Verdict::Unknown, &format!("fetch failed: {cause}"));
                return reaped;
            }
        }
    }
    let table = match busy_pids(runner, request.repo_dir) {
        Ok(table) => table,
        Err(why) => {
            reaped.entries = keep_all(Verdict::Unknown, &why);
            return reaped;
        }
    };
    let mut removals = 0;
    for (branch, wt) in &mine {
        let verdict = if (request.interrupted)() {
            Verdict::Deferred
        } else {
            decide(request, runner, wt, branch, &table, removals)
        };
        if matches!(
            verdict,
            Verdict::Removed(_) | Verdict::Would(_) | Verdict::Failed(_)
        ) {
            removals += 1;
        }
        reaped.entries.push(Entry {
            branch: branch.clone(),
            path: wt.path.clone(),
            verdict,
        });
    }
    reaped
}

#[cfg(test)]
mod tests;
