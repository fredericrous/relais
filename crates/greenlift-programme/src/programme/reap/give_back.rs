//! A held ticket gives back its dependency directories (follow-ups f200).
//!
//! t42's rule stands: a held ticket keeps its worktree, and a relaunch
//! continues there and reinstalls. What a held worktree gives back, once its
//! session has ended [`AFTER_SECS`] ago, is the ignored dependency
//! directories that make it heavy (`node_modules`, `target`, `.venv`), and
//! only when its work is safe elsewhere: a clean tree, no process inside,
//! HEAD equal to `origin/prog/<slug>/<id>` as last fetched (nothing is
//! fetched: a stale ref only keeps the directories).
//!
//! Each directory is renamed into the worktree's private git dir, then
//! deleted, so an interrupt never leaves half a `node_modules` in the tree
//! nor an untracked leftover that would fail the clean-tree gate; the next
//! give-back of the worktree deletes any leftover first. A marker in the
//! private git dir says the worktree was given back, so its shrunk size is
//! not taken for a ticket's footprint until it is reinstalled.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{
    busy_pids, git, local_gates, owned_by, owns_toplevel, parse_worktrees, Gate, Runner, Worktree,
    PROBE_WALL,
};
use crate::programme::disk_floor::human;
use crate::programme::say::{say, shown_path};
use crate::programme::worktree_budget::{MeasureSource, NewMeasure};
use crate::programme::Effects;

/// How long after its session ended a held worktree gives its dependencies
/// back.
pub const AFTER_SECS: i64 = 24 * 60 * 60;
/// The dependency directories given back. Admission's private
/// `DETECTED_DEP_NAMES` has no `.venv`; this list is the drive's own.
pub const DEP_DIRS: &[&str] = &["node_modules", "target", ".venv"];
/// How deep under the worktree's root a dependency directory is looked for.
const DEPTH: usize = 3;
/// The marker, in the worktree's private git dir.
const MARKER: &str = "greenlift-gave-back";
/// The prefix of a directory being deleted, in the private git dir.
const LEFTOVER: &str = "greenlift-give-back-";

/// What became of one worktree's dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    GaveBack(u64),
    Would(u64),
    Kept(String),
    /// A probe could not answer: kept.
    Unknown(String),
    /// A removal failed part way: kept what was left.
    Failed(String),
}

/// One worktree's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub branch: String,
    pub path: PathBuf,
    pub outcome: Outcome,
}

impl Entry {
    /// The report line. A kept worktree is said only on a dry run: a held
    /// ticket kept every pass would repeat it every minute.
    pub fn line(&self, effects: Effects) -> Option<String> {
        match &self.outcome {
            Outcome::GaveBack(bytes) => Some(format!(
                "gave back {} dependencies {}",
                self.branch,
                human(*bytes)
            )),
            Outcome::Would(bytes) => Some(format!(
                "would give back {} dependencies {}",
                self.branch,
                human(*bytes)
            )),
            Outcome::Kept(why) if effects == Effects::DryRun => {
                Some(format!("kept {} dependencies: {why}", self.branch))
            }
            Outcome::Kept(_) => None,
            Outcome::Unknown(why) => {
                Some(format!("kept {} dependencies: UNKNOWN: {why}", self.branch))
            }
            Outcome::Failed(why) => Some(format!("kept {} dependencies: {why}", self.branch)),
        }
    }
}

/// What one give-back did.
#[derive(Debug, Default)]
pub struct GaveBack {
    pub entries: Vec<Entry>,
    /// A line for the whole step instead of entries.
    pub note: Option<String>,
    /// The full size of each worktree given back, taken before the removal.
    pub measures: Vec<NewMeasure>,
}

impl GaveBack {
    pub fn troubled(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(entry.outcome, Outcome::Unknown(_) | Outcome::Failed(_)))
    }
}

/// What a pass asks of the give-back.
pub struct Request<'a> {
    pub repo_dir: &'a Path,
    pub slug: &'a str,
    /// Open tickets with no session at work whose newest session ended
    /// [`AFTER_SECS`] ago or more.
    pub candidates: &'a BTreeSet<String>,
    pub effects: Effects,
    pub interrupted: &'a dyn Fn() -> bool,
    /// Where `reap.lock` lives.
    pub lock_dir: &'a Path,
    /// The hourly sweep is running: touch nothing.
    pub sweep_running: bool,
}

/// The worktree's private git dir, from its `.git` file.
fn private_git_dir(worktree: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(worktree.join(".git")).ok()?;
    let named = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    let path = Path::new(named);
    Some(if path.is_absolute() {
        path.to_path_buf()
    } else {
        worktree.join(path)
    })
}

/// The dependency directories under `root`, at most [`DEPTH`] levels down:
/// real directories only (a symlink is never followed nor taken), none
/// looked for inside `.git` or inside another one found.
pub fn dependency_dirs(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            // `file_type` does not follow a symlink: a linked directory is
            // neither taken nor walked.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if !kind.is_dir() {
                continue;
            }
            let name = entry.file_name();
            if name == ".git" {
                continue;
            }
            if DEP_DIRS.iter().any(|dep| name == *dep) {
                found.push(entry.path());
            } else if depth + 1 < DEPTH {
                pending.push((entry.path(), depth + 1));
            }
        }
    }
    found.sort();
    found
}

/// Whether the worktree was given back and not reinstalled since: its size
/// then is not a ticket's footprint.
pub fn shrunk(worktree: &Path) -> bool {
    private_git_dir(worktree).is_some_and(|git_dir| git_dir.join(MARKER).exists())
        && dependency_dirs(worktree).is_empty()
}

/// Deletes the leftovers of an interrupted give-back. They sit in the
/// private git dir, so no gate sees them.
fn clear_leftovers(git_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(git_dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(LEFTOVER) {
            if let Err(error) = std::fs::remove_dir_all(entry.path()) {
                say(format_args!(
                    "greenlift: give back: {}",
                    delete_failed_line(&entry.path(), &error)
                ));
            }
        }
    }
}

fn delete_failed_line(path: &Path, error: &dyn std::fmt::Display) -> String {
    format!("could not delete {}: {error}", shown_path(path))
}

fn move_aside_failed_line(path: &Path, error: &dyn std::fmt::Display) -> String {
    format!("could not move {} aside: {error}", shown_path(path))
}

/// `reap.lock` for a write, none for a dry run; `Err` is the note to say.
fn take_lock(request: &Request<'_>) -> Result<Option<greenlift_core::procs::LockFile>, String> {
    if request.effects == Effects::DryRun {
        return Ok(None);
    }
    let path = request.lock_dir.join("reap.lock");
    std::fs::create_dir_all(request.lock_dir)
        .map_err(|cause| format!("UNKNOWN: {}: {cause}", request.lock_dir.display()))?;
    match greenlift_core::procs::LockFile::try_acquire_private(&path) {
        Ok(Some(lock)) => Ok(Some(lock)),
        Ok(None) => Err("give back busy".into()),
        Err(cause) => Err(format!("UNKNOWN: reap.lock: {cause}")),
    }
}

/// Gives back the candidates' dependency directories that pass every gate.
pub fn give_back(request: &Request<'_>, runner: &dyn Runner) -> GaveBack {
    let mut done = GaveBack::default();
    if request.candidates.is_empty() {
        return done;
    }
    let listed = match git(
        runner,
        request.repo_dir,
        &["worktree", "list", "--porcelain"],
        PROBE_WALL,
    ) {
        Ok(out) if out.code == 0 => parse_worktrees(&out.stdout),
        Ok(out) => {
            done.note = Some(format!("UNKNOWN: git worktree list exit {}", out.code));
            return done;
        }
        Err(cause) => {
            done.note = Some(format!("UNKNOWN: {cause}"));
            return done;
        }
    };
    // Only a worktree that still holds a dependency directory is worth a
    // look: a given-back one costs one directory walk per pass, no probe.
    let mine: Vec<(String, Worktree, Vec<PathBuf>)> = owned_by(&listed, request.slug)
        .filter_map(|(id, branch, wt)| {
            if !request.candidates.contains(id) || !wt.path.exists() {
                return None;
            }
            let deps = dependency_dirs(&wt.path);
            (!deps.is_empty()).then(|| (branch.to_string(), wt.clone(), deps))
        })
        .collect();
    if mine.is_empty() {
        return done;
    }
    if request.sweep_running {
        done.note = Some("give back: sweep running".into());
        return done;
    }
    let _lock = match take_lock(request) {
        Ok(lock) => lock,
        Err(note) => {
            done.note = Some(note);
            return done;
        }
    };
    let table = match busy_pids(runner, request.repo_dir) {
        Ok(table) => table,
        Err(why) => {
            done.entries = mine
                .into_iter()
                .map(|(branch, wt, _)| Entry {
                    branch,
                    path: wt.path,
                    outcome: Outcome::Unknown(why.clone()),
                })
                .collect();
            return done;
        }
    };
    for (branch, wt, deps) in mine {
        if (request.interrupted)() {
            done.note = Some("give back: interrupted; the rest waits for the next pass".into());
            break;
        }
        let (outcome, measure) = one(request, runner, &branch, &wt, deps, &table);
        if let Some(bytes) = measure {
            done.measures.push(NewMeasure {
                source: MeasureSource::GiveBack(branch.clone()),
                bytes,
            });
        }
        done.entries.push(Entry {
            branch,
            path: wt.path,
            outcome,
        });
    }
    done
}

/// The gates, then the removal, of one worktree; with the full size taken
/// before a removal that went through.
fn one(
    request: &Request<'_>,
    runner: &dyn Runner,
    branch: &str,
    wt: &Worktree,
    deps: Vec<PathBuf>,
    table: &[(u32, PathBuf)],
) -> (Outcome, Option<u64>) {
    let git_dir = match gates(request, runner, branch, wt, table) {
        Ok(git_dir) => git_dir,
        Err(outcome) => return (outcome, None),
    };
    let mut ignored = Vec::new();
    for dep in deps {
        let relative = dep
            .strip_prefix(&wt.path)
            .unwrap_or(&dep)
            .to_string_lossy()
            .into_owned();
        match git(
            runner,
            &wt.path,
            &["check-ignore", "-q", "--", &relative],
            PROBE_WALL,
        ) {
            // Exit 0 says ignored and 1 says not ignored (or tracked);
            // anything else is a question git could not answer, and keeps
            // the whole worktree as it is.
            Ok(out) if out.code == 0 => ignored.push(dep),
            Ok(out) if out.code == 1 => {}
            Ok(out) => {
                return (
                    Outcome::Unknown(format!("git check-ignore exited {}", out.code)),
                    None,
                )
            }
            Err(error) => return (Outcome::Unknown(format!("git check-ignore: {error}")), None),
        }
    }
    if ignored.is_empty() {
        return (
            Outcome::Kept("no ignored dependency directory".into()),
            None,
        );
    }
    let freed: u64 = ignored
        .iter()
        .map(|dep| greenlift_core::disk::tree_bytes(dep))
        .sum();
    if request.effects == Effects::DryRun {
        return (Outcome::Would(freed), None);
    }
    let full = greenlift_core::disk::tree_bytes(&wt.path);
    // A fresh look right before the removal.
    let fresh = match busy_pids(runner, &wt.path) {
        Ok(fresh) => fresh,
        Err(why) => return (Outcome::Unknown(why), None),
    };
    if let Some(outcome) = kept(local_gates(runner, wt, &fresh)) {
        return (outcome, None);
    }
    // The marker goes first: whatever happens to the removal after it, a
    // shrunk worktree is never taken for a ticket's footprint.
    if let Err(error) = std::fs::write(
        git_dir.join(MARKER),
        format!("{}\n", crate::programme::orchestrator::now_rfc3339()),
    ) {
        return (
            Outcome::Failed(format!("could not write the give-back marker: {error}")),
            None,
        );
    }
    for (index, dep) in ignored.iter().enumerate() {
        if (request.interrupted)() {
            // The marker is written but dependencies remain: `shrunk` needs
            // both, so the worktree still reads as full.
            return (Outcome::Kept("interrupted".into()), Some(full));
        }
        let aside = git_dir.join(format!("{LEFTOVER}{}-{index}", std::process::id()));
        if let Err(error) = std::fs::rename(dep, &aside) {
            return (
                Outcome::Failed(move_aside_failed_line(dep, &error)),
                Some(full),
            );
        }
        if let Err(error) = std::fs::remove_dir_all(&aside) {
            return (
                Outcome::Failed(delete_failed_line(&aside, &error)),
                Some(full),
            );
        }
    }
    (Outcome::GaveBack(freed), Some(full))
}

fn kept(gate: Gate) -> Option<Outcome> {
    match gate {
        Gate::Pass => None,
        Gate::Keep(why) => Some(Outcome::Kept(why)),
        Gate::Unknown(why) => Some(Outcome::Unknown(why)),
    }
}

/// The gates before any directory is looked at: the worktree's private git
/// dir when they pass (its leftovers deleted on a write), else why it stays.
fn gates(
    request: &Request<'_>,
    runner: &dyn Runner,
    branch: &str,
    wt: &Worktree,
    table: &[(u32, PathBuf)],
) -> Result<PathBuf, Outcome> {
    if wt.locked {
        return Err(Outcome::Kept("locked".into()));
    }
    if wt.prunable {
        return Err(Outcome::Kept("prunable".into()));
    }
    if wt.path.join(".no-sweep").exists() {
        return Err(Outcome::Kept("opted out (.no-sweep)".into()));
    }
    if !owns_toplevel(runner, wt) {
        return Err(Outcome::Kept("not its own top level".into()));
    }
    let Some(git_dir) = private_git_dir(&wt.path) else {
        return Err(Outcome::Unknown("no private git dir".into()));
    };
    if request.effects == Effects::Write {
        clear_leftovers(&git_dir);
    }
    if let Some(outcome) = kept(local_gates(runner, wt, table)) {
        return Err(outcome);
    }
    if let Some(outcome) = kept(pushed_gate(runner, wt, branch)) {
        return Err(outcome);
    }
    Ok(git_dir)
}

/// HEAD equals `origin/<branch>` as last fetched.
fn pushed_gate(runner: &dyn Runner, wt: &Worktree, branch: &str) -> Gate {
    let head = match git(runner, &wt.path, &["rev-parse", "HEAD"], PROBE_WALL) {
        Ok(out) if out.code == 0 => out.stdout.trim().to_string(),
        Ok(out) => return Gate::Unknown(format!("git rev-parse exit {}", out.code)),
        Err(e) => return Gate::Unknown(e),
    };
    let remote = format!("refs/remotes/origin/{branch}");
    match git(
        runner,
        &wt.path,
        &["rev-parse", "--verify", "-q", &remote],
        PROBE_WALL,
    ) {
        Ok(out) if out.code == 0 && out.stdout.trim() == head => Gate::Pass,
        Ok(out) if out.code == 0 => Gate::Keep(format!(
            "HEAD {} not on origin/{branch}",
            head.chars().take(9).collect::<String>()
        )),
        Ok(_) => Gate::Keep(format!("no origin/{branch}: unpushed")),
        Err(e) => Gate::Unknown(e),
    }
}

/// Whether the ticket's worktree HEAD is on `origin/prog/<slug>/<id>` as
/// last fetched, with the worktree's path: `false` when not (or no such
/// ref), `None` when the ticket has no worktree here or git cannot tell. A
/// stale ref reads `false`: the answer is a lower bound.
pub fn pushed(
    runner: &dyn Runner,
    repo_dir: &Path,
    slug: &str,
    id: &str,
) -> Option<(bool, PathBuf)> {
    let wt = worktree_of(runner, repo_dir, slug, id)?;
    let branch = format!("prog/{slug}/{id}");
    match pushed_gate(runner, &wt, &branch) {
        Gate::Pass => Some((true, wt.path)),
        Gate::Keep(_) => Some((false, wt.path)),
        Gate::Unknown(_) => None,
    }
}

/// The worktree of `prog/<slug>/<id>` in the repository, when there is one.
pub fn worktree_of(runner: &dyn Runner, repo_dir: &Path, slug: &str, id: &str) -> Option<Worktree> {
    let out = git(
        runner,
        repo_dir,
        &["worktree", "list", "--porcelain"],
        PROBE_WALL,
    )
    .ok()?;
    if out.code != 0 {
        return None;
    }
    let listed = parse_worktrees(&out.stdout);
    let found = owned_by(&listed, slug)
        .find(|(owned, _, wt)| *owned == id && wt.path.exists())
        .map(|(_, _, wt)| wt.clone());
    found
}

/// The full size of each ticket's worktree, for a session that ended
/// (f200's cold start): `(id, bytes)`, 0 for a worktree given back and not
/// reinstalled (seen, never a footprint). A ticket with no worktree here is
/// left out. `Err` says why the worktrees could not be listed.
pub fn measure(
    runner: &dyn Runner,
    repo_dir: &Path,
    slug: &str,
    ids: &BTreeSet<String>,
) -> Result<Vec<(String, u64)>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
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
        .filter_map(|(id, _, wt)| {
            if !ids.contains(id) || !wt.path.exists() {
                return None;
            }
            let bytes = if shrunk(&wt.path) {
                0
            } else {
                greenlift_core::disk::tree_bytes(&wt.path)
            };
            Some((id.to_string(), bytes))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ids, sh, world, Stub};
    use super::*;

    const CONTROL: &str = "/r/a\nb\rc\u{1b}d";
    const PLAIN: &str = r#"/r/my dir/é 'q' "d" \x"#;

    #[test]
    fn a_delete_failure_line_escapes_control_characters_in_its_path() {
        assert_eq!(
            delete_failed_line(Path::new(CONTROL), &"denied"),
            r"could not delete /r/a\nb\rc\u{1b}d: denied"
        );
        assert_eq!(
            delete_failed_line(Path::new(PLAIN), &"denied"),
            r#"could not delete /r/my dir/é 'q' "d" \x: denied"#
        );
    }

    #[test]
    fn a_move_failure_line_escapes_control_characters_in_its_path() {
        assert_eq!(
            move_aside_failed_line(Path::new(CONTROL), &"denied"),
            r"could not move /r/a\nb\rc\u{1b}d aside: denied"
        );
        assert_eq!(
            move_aside_failed_line(Path::new(PLAIN), &"denied"),
            r#"could not move /r/my dir/é 'q' "d" \x aside: denied"#
        );
    }

    /// A held worktree with an ignored, installed `node_modules`, pushed.
    fn held(fixture: &super::super::tests::World, id: &str) -> PathBuf {
        let path = fixture.worktree(id);
        std::fs::write(path.join(".gitignore"), "node_modules/\n.venv/\n").expect("ignore");
        sh(&path, &["add", ".gitignore"]);
        sh(&path, &["commit", "-m", "ignore"]);
        sh(&path, &["push", "origin", &format!("prog/p/{id}")]);
        let modules = path.join("node_modules/left-pad");
        std::fs::create_dir_all(&modules).expect("modules");
        std::fs::write(modules.join("index.js"), vec![b'x'; 4096]).expect("file");
        path
    }

    fn request<'a>(
        fixture: &'a super::super::tests::World,
        candidates: &'a BTreeSet<String>,
        effects: Effects,
    ) -> Request<'a> {
        Request {
            repo_dir: &fixture.clone,
            slug: "p",
            candidates,
            effects,
            interrupted: &|| false,
            lock_dir: &fixture.lock,
            sweep_running: false,
        }
    }

    #[test]
    fn a_pushed_clean_held_worktree_gives_back_its_ignored_dependencies() {
        let fixture = world("give-back");
        let path = held(&fixture, "t1");
        let candidates = ids(&["t1"]);
        assert_eq!(
            pushed(&Stub::default(), &fixture.clone, "p", "t1").map(|(on, _)| on),
            Some(true),
            "the fixture's branch is on origin, so the gate is open"
        );
        let dry = give_back(
            &request(&fixture, &candidates, Effects::DryRun),
            &Stub::default(),
        );
        assert!(
            matches!(dry.entries[0].outcome, Outcome::Would(bytes) if bytes >= 4096),
            "{:?}",
            dry.entries
        );
        assert!(
            path.join("node_modules").exists(),
            "a dry run removes nothing"
        );
        assert!(dry.measures.is_empty(), "a dry run records nothing");
        let done = give_back(
            &request(&fixture, &candidates, Effects::Write),
            &Stub::default(),
        );
        assert!(
            matches!(done.entries[0].outcome, Outcome::GaveBack(_)),
            "{:?}",
            done.entries
        );
        assert!(!path.join("node_modules").exists());
        assert!(path.join(".gitignore").exists(), "the worktree stays");
        assert_eq!(done.measures.len(), 1);
        assert_eq!(done.measures[0].source.key(), "give_back:prog/p/t1");
        assert!(
            done.measures[0].bytes >= 4096,
            "the full size, taken before"
        );
        assert!(shrunk(&path));
        // Given back: the next pass has nothing to look at.
        let again = give_back(
            &request(&fixture, &candidates, Effects::Write),
            &Stub::default(),
        );
        assert!(again.entries.is_empty(), "{:?}", again.entries);
        // A reinstall makes it a ticket's size again.
        std::fs::create_dir_all(path.join("node_modules/x")).expect("reinstall");
        assert!(!shrunk(&path));
    }

    #[test]
    fn an_unpushed_head_keeps_its_dependencies() {
        let fixture = world("give-back-unpushed");
        let path = held(&fixture, "t1");
        std::fs::write(path.join("b.txt"), "b\n").expect("write");
        sh(&path, &["add", "b.txt"]);
        sh(&path, &["commit", "-m", "b"]);
        let candidates = ids(&["t1"]);
        let done = give_back(
            &request(&fixture, &candidates, Effects::Write),
            &Stub::default(),
        );
        assert!(
            matches!(&done.entries[0].outcome, Outcome::Kept(why) if why.contains("not on origin")),
            "{:?}",
            done.entries
        );
        assert!(path.join("node_modules").exists());
        assert_eq!(
            pushed(&Stub::default(), &fixture.clone, "p", "t1").map(|(on, _)| on),
            Some(false)
        );
        assert_eq!(pushed(&Stub::default(), &fixture.clone, "p", "t9"), None);
    }

    #[test]
    fn a_dirty_tree_a_tracked_target_and_a_symlink_keep_theirs() {
        let fixture = world("give-back-kept");
        let dirty = held(&fixture, "t1");
        std::fs::write(dirty.join("wip.txt"), "wip\n").expect("write");
        let tracked = fixture.worktree("t2");
        std::fs::create_dir_all(tracked.join("target")).expect("target");
        std::fs::write(tracked.join("target/kept.txt"), "k\n").expect("write");
        sh(&tracked, &["add", "target/kept.txt"]);
        sh(&tracked, &["commit", "-m", "tracked target"]);
        sh(&tracked, &["push", "origin", "prog/p/t2"]);
        let linked = fixture.worktree("t3");
        std::fs::create_dir_all(fixture.root.join("elsewhere")).expect("elsewhere");
        #[cfg(unix)]
        std::os::unix::fs::symlink(fixture.root.join("elsewhere"), linked.join("node_modules"))
            .expect("symlink");
        assert!(
            dependency_dirs(&linked).is_empty(),
            "a symlink is never taken"
        );
        let candidates = ids(&["t1", "t2", "t3"]);
        let done = give_back(
            &request(&fixture, &candidates, Effects::Write),
            &Stub::default(),
        );
        let outcome = |branch: &str| {
            done.entries
                .iter()
                .find(|entry| entry.branch == branch)
                .map(|entry| entry.outcome.clone())
        };
        assert!(
            matches!(outcome("prog/p/t1"), Some(Outcome::Kept(why)) if why.starts_with("dirty")),
            "{:?}",
            done.entries
        );
        assert!(
            matches!(outcome("prog/p/t2"), Some(Outcome::Kept(why)) if why.contains("no ignored")),
            "{:?}",
            done.entries
        );
        assert_eq!(outcome("prog/p/t3"), None, "{:?}", done.entries);
        assert!(dirty.join("node_modules").exists());
        assert!(tracked.join("target/kept.txt").exists());
        assert!(fixture.root.join("elsewhere").exists());
    }

    #[test]
    fn a_leftover_of_an_interrupted_give_back_is_deleted_and_never_seen_by_git() {
        let fixture = world("give-back-leftover");
        let path = held(&fixture, "t1");
        let git_dir = private_git_dir(&path).expect("git dir");
        let leftover = git_dir.join(format!("{LEFTOVER}1-0"));
        std::fs::create_dir_all(leftover.join("deep")).expect("leftover");
        let status = sh(&path, &["status", "--porcelain", "--untracked-files=all"]);
        assert!(status.trim().is_empty(), "{status}");
        let candidates = ids(&["t1"]);
        give_back(
            &request(&fixture, &candidates, Effects::Write),
            &Stub::default(),
        );
        assert!(!leftover.exists());
    }

    #[test]
    fn a_session_end_measures_the_full_worktree_and_a_given_back_one_as_zero() {
        let fixture = world("measure");
        let path = held(&fixture, "t1");
        fixture.worktree("t2");
        let all = ids(&["t1", "t2", "t9"]);
        let sizes = measure(&Stub::default(), &fixture.clone, "p", &all).expect("listed");
        assert_eq!(sizes.len(), 2, "{sizes:?}");
        let t1 = sizes.iter().find(|(id, _)| id == "t1").expect("t1").1;
        assert!(t1 >= 4096, "{t1}");
        let candidates = ids(&["t1"]);
        give_back(
            &request(&fixture, &candidates, Effects::Write),
            &Stub::default(),
        );
        let after = measure(&Stub::default(), &fixture.clone, "p", &ids(&["t1"])).expect("listed");
        assert_eq!(after, vec![("t1".to_string(), 0)]);
        assert!(path.exists());
        let nowhere = fixture.root.join("no-such-repository");
        assert!(
            measure(&Stub::default(), &nowhere, "p", &ids(&["t1"])).is_err(),
            "a repository that cannot be listed is an error, not an empty answer"
        );
    }

    #[test]
    fn a_listed_worktree_whose_directory_is_gone_is_not_measured_nor_found() {
        let fixture = world("gone-directory");
        let gone = fixture.worktree("t1");
        fixture.worktree("t2");
        std::fs::remove_dir_all(&gone).expect("remove");
        let sizes =
            measure(&Stub::default(), &fixture.clone, "p", &ids(&["t1", "t2"])).expect("listed");
        let measured: Vec<&str> = sizes.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(measured, ["t2"]);
        assert_eq!(
            worktree_of(&Stub::default(), &fixture.clone, "p", "t1"),
            None
        );
        assert!(worktree_of(&Stub::default(), &fixture.clone, "p", "t2").is_some());
    }
}
