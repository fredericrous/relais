//! A retaken ticket takes in the pushed commits: before a launch starts its
//! session, this host's `prog/<slug>/<id>` is brought up to origin's tip. A
//! branch that is only behind is fast-forwarded; one that cannot be is set
//! aside: its old tip is kept in `refs/set-aside/<slug>/<id>/<sha>`, the
//! worktree holding it is detached where it stands, and the branch moves to
//! origin's tip. No step loses work, and no failure stops the launch.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use greenlift_core::procs::{
    interrupt, run_read_with_timeout, run_with_timeout, Ended, ProcessEnd,
};

use super::super::load::{remote_git, telling_line};
use super::super::merge_driver::shell_quote;
use super::super::reap::parse_worktrees;

/// How every line about a catch-up starts.
pub const PREFIX: &str = "greenlift: catch-up:";

/// How the line said before origin is asked starts: progress, not a change.
pub const READING: &str = "greenlift: catch-up: reading origin";

/// What a launch says on the first deferred signal; neither line is a change
/// to a branch.
pub const STOPPING: &str =
    "greenlift: catch-up: stopping after the current step, then releasing the claim";
pub const REPEAT: &str = "greenlift: catch-up: another Ctrl-C will not end it sooner";

/// How long every repository's reads of origin may take together.
const NETWORK_LIMIT: Duration = Duration::from_secs(60);

/// How long one local git command may take.
const LOCAL_LIMIT: Duration = Duration::from_secs(60);

/// Why git cannot run in a worktree deleted without `git worktree prune`.
const GONE: &str = "its worktree's directory is gone";

/// git's status for `ls-remote --exit-code` when origin has no such ref.
const NO_SUCH_REF: i32 = 2;

/// git's status for `remote get-url` when there is no such remote.
const NO_SUCH_REMOTE: i32 = 2;

/// A repository the ticket touches.
pub struct Repository {
    pub name: String,
    pub dir: PathBuf,
}

/// What the new session is told.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CatchUp {
    /// Each change made and each step that failed, already said.
    pub changes: Vec<String>,
    /// The old tips earlier launches set aside.
    pub kept: Vec<String>,
}

/// Brings the ticket's branch up to date in each of `repositories` that has
/// one. `say` gets each line as it happens; `stop` is asked between git
/// commands: once true, nothing more is written and no further repository is
/// visited.
pub fn catch_up(
    repositories: &[Repository],
    slug: &str,
    id: &str,
    stop: &dyn Fn() -> bool,
    say: &mut dyn FnMut(&str),
) -> CatchUp {
    let deadline = Instant::now() + NETWORK_LIMIT;
    let mut caught = CatchUp::default();
    for repository in repositories {
        if stop() {
            break;
        }
        if !repository.dir.join(".git").exists() {
            continue;
        }
        let ticket = Ticket::new(repository, slug, id);
        match ticket.kept_lines() {
            Ok(kept) => caught.kept.extend(kept),
            Err(line) => {
                say(&line);
                caught.changes.push(line);
            }
        }
        if stop() {
            break;
        }
        for line in ticket.bring_up(deadline, stop, say) {
            say(&line);
            caught.changes.push(line);
        }
    }
    caught
}

/// The ticket's branch in one repository.
struct Ticket<'a> {
    repo: &'a str,
    dir: &'a Path,
    /// `prog/<slug>/<id>`.
    branch: String,
    /// `refs/heads/prog/<slug>/<id>`.
    local: String,
    /// `refs/remotes/origin/prog/<slug>/<id>`.
    tracking: String,
    /// `refs/set-aside/<slug>/<id>`.
    aside: String,
}

/// A worktree holding the branch.
struct Holder {
    path: PathBuf,
    clean: bool,
}

impl<'a> Ticket<'a> {
    fn new(repository: &'a Repository, slug: &str, id: &str) -> Self {
        let branch = format!("prog/{slug}/{id}");
        Self {
            repo: &repository.name,
            dir: &repository.dir,
            local: format!("refs/heads/{branch}"),
            tracking: format!("refs/remotes/origin/{branch}"),
            aside: format!("refs/set-aside/{slug}/{id}"),
            branch,
        }
    }

    /// A line saying `what` of this repository.
    fn line(&self, what: &str) -> String {
        format!("{PREFIX} {}: {what}", self.repo)
    }

    fn failed(&self, what: &str, why: &str, next: &str) -> String {
        self.line(&format!("could not {what}: {why}; next: {next}"))
    }

    fn git_line(&self, dir: &Path, rest: &str) -> String {
        format!("git -C {} {rest}", shell_quote(&dir.to_string_lossy()))
    }

    /// The command that shows the commits `kept` holds and origin does not.
    fn see(&self, kept: &str) -> String {
        self.git_line(
            self.dir,
            &format!("log --oneline origin/{}..{kept}", self.branch),
        )
    }

    /// One line per set-aside tip, or the line saying they could not be listed.
    fn kept_lines(&self) -> Result<Vec<String>, String> {
        let listed = local(
            self.dir,
            &["for-each-ref", "--format=%(refname)", &self.aside],
        );
        match listed {
            Ok(text) => Ok(text
                .lines()
                .map(|kept| {
                    self.line(&format!(
                        "an old tip of {} is kept in {kept}; see: {}",
                        self.branch,
                        self.see(kept)
                    ))
                })
                .collect()),
            Err(why) => Err(self.failed(
                "list the set-aside tips",
                &why,
                &self.git_line(self.dir, &format!("for-each-ref {}", self.aside)),
            )),
        }
    }

    /// The commit `name` points at; `None` when there is no such ref.
    fn tip(&self, name: &str) -> Result<Option<String>, String> {
        let end = ended(self.dir, &["rev-parse", "--verify", "--quiet", name])?;
        match end.ended.succeeded() {
            true => Ok(Some(end.stdout.trim().to_string())),
            false if end.stderr.trim().is_empty() => Ok(None),
            false => Err(why_of(&end)),
        }
    }

    fn is_ancestor(&self, older: &str, newer: &str) -> Result<bool, String> {
        let end = ended(self.dir, &["merge-base", "--is-ancestor", older, newer])?;
        match end.ended {
            Ended::Exited(0) => Ok(true),
            Ended::Exited(1) => Ok(false),
            Ended::Exited(_) | Ended::TimedOut | Ended::Cancelled | Ended::Signalled => {
                Err(why_of(&end))
            }
        }
    }

    /// The lines of what was changed or failed; none when nothing was.
    fn bring_up(
        &self,
        deadline: Instant,
        stop: &dyn Fn() -> bool,
        say: &mut dyn FnMut(&str),
    ) -> Vec<String> {
        let read = |why: String| {
            vec![self.failed(
                &format!("read {}", self.branch),
                &why,
                &self.git_line(self.dir, "status"),
            )]
        };
        match self.tip(&self.local) {
            Ok(Some(_)) => {}
            Ok(None) => return Vec::new(),
            Err(why) => return read(why),
        }
        match ended(self.dir, &["remote", "get-url", "origin"]) {
            Ok(end) if end.ended == Ended::Exited(NO_SUCH_REMOTE) => return Vec::new(),
            Ok(end) if end.ended.succeeded() => {}
            Ok(end) => return read(why_of(&end)),
            Err(why) => return read(why),
        }
        say(&format!("{READING} for {} in {}", self.branch, self.repo));
        let mut lines = Vec::new();
        match self.fetch(deadline) {
            Ok(Fetched::Absent) => return lines,
            Ok(Fetched::Updated) => {}
            // A signal ended the read: the launch says so.
            Err(_) if stop() => return lines,
            Err(why) => lines.push(self.failed(
                &format!(
                    "fetch {} from origin (the last fetched origin/ ref is used)",
                    self.branch
                ),
                &why,
                &self.git_line(self.dir, &format!("fetch origin {}", self.branch)),
            )),
        }
        // Read after the fetch: it may have taken long.
        let (old, target) = match (self.tip(&self.local), self.tip(&self.tracking)) {
            (Ok(Some(old)), Ok(Some(target))) => (old, target),
            (Ok(_), Ok(_)) => return lines,
            (Err(why), _) | (_, Err(why)) => {
                lines.extend(read(why));
                return lines;
            }
        };
        match self.held(&old, &target) {
            Ok(true) => {}
            Ok(false) if stop() => {}
            Ok(false) => lines.extend(self.advance(&old, &target, stop)),
            Err(why) => lines.extend(read(why)),
        }
        lines
    }

    fn fetch(&self, deadline: Instant) -> Result<Fetched, String> {
        let remote = |args: &[&str]| {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("out of time".to_string());
            }
            let mut command = remote_git(self.dir);
            command.args(args);
            run_read_with_timeout(command, left, interrupt::flag())
                .map_err(|error| error.to_string())
        };
        let asked = remote(&["ls-remote", "--exit-code", "origin", &self.local])?;
        match asked.ended {
            Ended::Exited(NO_SUCH_REF) => return Ok(Fetched::Absent),
            Ended::Exited(0) => {}
            Ended::Exited(_) | Ended::TimedOut | Ended::Cancelled | Ended::Signalled => {
                return Err(why_of(&asked))
            }
        }
        // Its own refspec: `remote.origin.fetch` may not cover the branch.
        let refspec = format!("+{}:{}", self.local, self.tracking);
        let fetched = remote(&["fetch", "-q", "--no-tags", "origin", &refspec])?;
        match fetched.ended.succeeded() {
            true => Ok(Fetched::Updated),
            false => Err(why_of(&fetched)),
        }
    }

    /// Whether the local branch has held `target`: equal, ahead, or rebased
    /// here since that push.
    fn held(&self, old: &str, target: &str) -> Result<bool, String> {
        if self.is_ancestor(target, old)? {
            return Ok(true);
        }
        let reflog = local(self.dir, &["log", "-g", "--format=%H", &self.local, "--"])?;
        Ok(reflog.lines().any(|held| held == target))
    }

    fn holders(&self) -> Result<Vec<Holder>, String> {
        let listed = local(self.dir, &["worktree", "list", "--porcelain"])?;
        parse_worktrees(&listed)
            .into_iter()
            .filter(|tree| tree.branch.as_deref() == Some(self.local.as_str()))
            .map(|tree| {
                // A directory that is gone has nothing to be dirty; git says
                // why the branch cannot move.
                let clean = !tree.path.exists()
                    || local(
                        &tree.path,
                        &["status", "--porcelain", "--untracked-files=normal"],
                    )?
                    .is_empty();
                Ok(Holder {
                    path: tree.path,
                    clean,
                })
            })
            .collect()
    }

    /// Moves the branch from `old` to `target`, which it never held.
    fn advance(&self, old: &str, target: &str, stop: &dyn Fn() -> bool) -> Vec<String> {
        let checked = self
            .is_ancestor(old, target)
            .and_then(|behind| Ok((behind, self.holders()?)));
        let (behind, holders) = match checked {
            Ok(checked) => checked,
            Err(why) => {
                return vec![self.failed(
                    &format!("look at {}", self.branch),
                    &why,
                    &self.git_line(self.dir, "worktree list"),
                )]
            }
        };
        if stop() {
            return Vec::new();
        }
        let forward = |place: String| {
            vec![self.line(&format!(
                "fast-forwarded {} to origin's {} (was {}){place}",
                self.branch,
                short(target),
                short(old)
            ))]
        };
        match holders.as_slice() {
            [] if behind => match local(self.dir, &["branch", "-f", &self.branch, target]) {
                Ok(_) => forward(String::new()),
                Err(why) => vec![self.not_moved(&why, "")],
            },
            [holder] if behind && holder.clean => {
                let merged = ended(
                    &holder.path,
                    &["merge", "--ff-only", "--no-overwrite-ignore", "-q", target],
                );
                match merged {
                    Ok(end) if end.ended.succeeded() => {
                        forward(format!(" in {}", holder.path.display()))
                    }
                    Ok(end) if end.stderr.contains("would be overwritten") => {
                        self.set_aside(old, target, &holders, stop)
                    }
                    Ok(end) => vec![self.not_moved(&why_of(&end), "")],
                    Err(_) if is_gone(&holder.path) => vec![self.not_moved(GONE, "")],
                    Err(why) => vec![self.not_moved(&why, "")],
                }
            }
            _ => self.set_aside(old, target, &holders, stop),
        }
    }

    /// A line saying the branch stayed where it was, after `done`.
    fn not_moved(&self, why: &str, done: &str) -> String {
        self.failed(
            &format!("move {}, left unmoved{done}", self.branch),
            why,
            &self.git_line(self.dir, "worktree list"),
        )
    }

    /// Keeps `old` in a ref, detaches each holder and moves the branch. In
    /// that order, so any prefix of the steps loses nothing.
    fn set_aside(
        &self,
        old: &str,
        target: &str,
        holders: &[Holder],
        stop: &dyn Fn() -> bool,
    ) -> Vec<String> {
        let kept = format!("{}/{}", self.aside, short(old));
        if let Err(why) = local(self.dir, &["update-ref", &kept, old]) {
            return vec![self.not_moved(&why, "")];
        }
        let mut detached = String::new();
        let stopped = |detached: &str| {
            let done = format!(" (its tip is also in {kept}){detached}");
            vec![self.not_moved("interrupted", &done)]
        };
        for holder in holders {
            if stop() {
                return stopped(&detached);
            }
            // `switch`, never `checkout`: that cancels a merge in progress.
            // A failing `post-checkout` hook fails a switch that did detach.
            let failure = local(&holder.path, &["switch", "-q", "--detach"]).err();
            // Exit 1 alone says detached: any other end leaves it unknown.
            let detached_head = ended(&holder.path, &["symbolic-ref", "-q", "HEAD"])
                .is_ok_and(|end| end.ended == Ended::Exited(1));
            if let Some(why) = failure.filter(|_| !detached_head) {
                // No command runs in a directory that is gone: name the
                // repository's own list, which shows the stale worktree.
                let (why, next) = if is_gone(&holder.path) {
                    (GONE.to_string(), self.git_line(self.dir, "worktree list"))
                } else {
                    (why, self.git_line(&holder.path, "status"))
                };
                return vec![self.failed(
                    &format!(
                        "detach {}, so {} is left unmoved (its tip is also in {kept}){detached}",
                        holder.path.display(),
                        self.branch
                    ),
                    &why,
                    &next,
                )];
            }
            detached.push_str(&format!(
                "; {} is left detached with its files",
                holder.path.display()
            ));
        }
        if stop() {
            return stopped(&detached);
        }
        if let Err(why) = local(self.dir, &["branch", "-f", &self.branch, target]) {
            return vec![self.not_moved(&why, &format!(" (its tip is also in {kept}){detached}"))];
        }
        vec![self.line(&format!(
            "set aside: moved {} to origin's {}; the old tip is kept in {kept}{detached}; see: {}",
            self.branch,
            short(target),
            self.see(&kept)
        ))]
    }
}

/// What asking origin for the branch gave.
enum Fetched {
    /// Origin has no such branch.
    Absent,
    Updated,
}

/// A local git in `dir`, in its own process group, so a terminal's Ctrl-C
/// does not reach it mid-write. Its output is captured.
fn ended(dir: &Path, args: &[&str]) -> Result<ProcessEnd, String> {
    let mut command = greenlift_core::git::git_command(dir);
    // git's words are read: keep them in English.
    command.env("LC_ALL", "C").args(args);
    run_with_timeout(command, LOCAL_LIMIT, None, None).map_err(|error| error.to_string())
}

/// What [`ended`] printed on exit 0, else why not.
fn local(dir: &Path, args: &[&str]) -> Result<String, String> {
    let end = ended(dir, args)?;
    match end.ended.succeeded() {
        true => Ok(end.stdout),
        false => Err(why_of(&end)),
    }
}

/// Whether no directory stands at `path`. One that cannot be read is not
/// called gone.
fn is_gone(path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(found) => !found.is_dir(),
        Err(error) => matches!(
            error.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
        ),
    }
}

/// git's most telling line, else how it ended.
fn why_of(end: &ProcessEnd) -> String {
    telling_line(&end.stderr).unwrap_or_else(|| end.ended.describe())
}

fn short(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_core::test_support::{short_temp_dir, TempDir};

    const BRANCH: &str = "prog/p/t1";

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = greenlift_core::git::git_command(dir)
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn commit(dir: &Path, file: &str) -> String {
        std::fs::write(dir.join(file), file).expect("file");
        git(dir, &["add", file]);
        git(dir, &["commit", "-q", "-m", file]);
        git(dir, &["rev-parse", "HEAD"])
    }

    /// `node` has a worktree on the ticket branch at `old`; origin's branch
    /// is one commit ahead at `pushed`, not yet fetched by `node`.
    struct World {
        _scratch: TempDir,
        node: PathBuf,
        tree: PathBuf,
        old: String,
        pushed: String,
    }

    impl World {
        fn new(tag: &str) -> Self {
            let scratch = short_temp_dir(&format!("catch-up-{tag}"));
            let root = scratch.to_path_buf();
            let (origin, node, peer, tree) = (
                root.join("origin.git"),
                root.join("node"),
                root.join("peer"),
                root.join("tree"),
            );
            git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
            git(&root, &["clone", "-q", "origin.git", "node"]);
            git(&node, &["config", "user.name", "test"]);
            git(&node, &["config", "user.email", "test@example.com"]);
            git(&node, &["config", "core.hooksPath", "/dev/null"]);
            git(&node, &["config", "commit.gpgsign", "false"]);
            git(&node, &["checkout", "-q", "-b", "main"]);
            commit(&node, "base");
            git(&node, &["push", "-q", "origin", "main"]);
            let tree_arg = tree.to_str().expect("utf8");
            git(&node, &["worktree", "add", "-q", "-b", BRANCH, tree_arg]);
            let old = commit(&tree, "one");
            git(&tree, &["push", "-q", "origin", BRANCH]);
            git(
                &root,
                &["clone", "-q", origin.to_str().expect("utf8"), "peer"],
            );
            git(&peer, &["checkout", "-q", BRANCH]);
            let pushed = commit(&peer, "two");
            git(&peer, &["push", "-q", "origin", BRANCH]);
            Self {
                _scratch: scratch,
                node,
                tree,
                old,
                pushed,
            }
        }

        fn run_until(&self, stop: &dyn Fn() -> bool) -> (CatchUp, Vec<String>) {
            let repositories = [Repository {
                name: "node".to_string(),
                dir: self.node.clone(),
            }];
            let mut said = Vec::new();
            let caught = catch_up(&repositories, "p", "t1", stop, &mut |line| {
                said.push(line.to_string())
            });
            (caught, said)
        }

        fn run(&self) -> CatchUp {
            self.run_until(&|| false).0
        }

        fn tip(&self) -> String {
            git(&self.node, &["rev-parse", BRANCH])
        }

        fn kept(&self) -> String {
            format!("refs/set-aside/p/t1/{}", short(&self.old))
        }

        fn assert_set_aside(&self, caught: &CatchUp) {
            assert_eq!(caught.changes.len(), 1, "{caught:?}");
            let line = &caught.changes[0];
            assert!(line.starts_with("greenlift: catch-up: node: "), "{line}");
            assert!(line.contains(&self.kept()), "{line}");
            assert!(line.contains("log --oneline origin/prog/p/t1.."), "{line}");
            assert_eq!(self.tip(), self.pushed);
            assert_eq!(git(&self.node, &["rev-parse", &self.kept()]), self.old);
        }
    }

    fn detached(tree: &Path) -> bool {
        git(tree, &["rev-parse", "--abbrev-ref", "HEAD"]) == "HEAD"
    }

    #[test]
    fn a_clean_worktree_that_is_behind_is_fast_forwarded() {
        let world = World::new("ff");
        let (caught, said) = world.run_until(&|| false);
        assert_eq!(world.tip(), world.pushed);
        assert!(world.tree.join("two").exists());
        assert_eq!(caught.changes.len(), 1, "{caught:?}");
        assert!(caught.changes[0].contains("fast-forwarded"), "{caught:?}");
        assert!(said[0].starts_with(READING), "{said:?}");
        assert_eq!(said[1..], caught.changes);
        assert_eq!(world.run(), CatchUp::default(), "a second launch");
    }

    #[test]
    fn a_branch_checked_out_nowhere_is_fast_forwarded() {
        let world = World::new("nowhere");
        git(
            &world.node,
            &["worktree", "remove", world.tree.to_str().expect("utf8")],
        );
        world.run();
        assert_eq!(world.tip(), world.pushed);
    }

    #[test]
    fn a_dirty_worktree_is_set_aside_with_its_files() {
        let world = World::new("dirty");
        std::fs::write(world.tree.join("unsaved"), "work").expect("unsaved");
        let caught = world.run();
        world.assert_set_aside(&caught);
        assert!(detached(&world.tree));
        assert!(world.tree.join("unsaved").exists());
        let later = world.run();
        assert!(later.changes.is_empty(), "{later:?}");
        assert!(later.kept[0].contains(&world.kept()), "{later:?}");
    }

    #[test]
    fn a_diverged_branch_is_set_aside() {
        let world = World::new("diverged");
        let own = commit(&world.tree, "own");
        let caught = world.run();
        assert_eq!(world.tip(), world.pushed);
        let kept = format!("refs/set-aside/p/t1/{}", short(&own));
        assert_eq!(git(&world.node, &["rev-parse", &kept]), own);
        assert!(caught.changes[0].contains(&kept), "{caught:?}");
        assert!(detached(&world.tree));
    }

    #[test]
    fn an_ignored_file_in_the_way_is_kept() {
        let world = World::new("ignored");
        std::fs::create_dir_all(world.node.join(".git/info")).expect("info");
        std::fs::write(world.node.join(".git/info/exclude"), "two\n").expect("exclude");
        std::fs::write(world.tree.join("two"), "mine").expect("ignored");
        let caught = world.run();
        world.assert_set_aside(&caught);
        assert_eq!(
            std::fs::read_to_string(world.tree.join("two")).expect("two"),
            "mine"
        );
    }

    #[test]
    fn an_ahead_or_rebased_branch_is_untouched() {
        let world = World::new("ahead");
        world.run();
        let ahead = commit(&world.tree, "own");
        assert!(world.run().changes.is_empty());
        assert_eq!(world.tip(), ahead);
        git(&world.tree, &["reset", "-q", "--hard", &world.old]);
        let rebased = commit(&world.tree, "again");
        assert!(world.run().changes.is_empty());
        assert_eq!(world.tip(), rebased);
    }

    #[test]
    fn a_branch_under_a_rebase_is_not_moved() {
        let world = World::new("rebase");
        let stopped = greenlift_core::git::git_command(&world.tree)
            .args(["rebase", "--force-rebase", "--exec", "false", "HEAD~1"])
            .output()
            .expect("git runs");
        assert!(!stopped.status.success());
        let caught = world.run();
        assert_eq!(world.tip(), world.old);
        assert_eq!(caught.changes.len(), 1, "{caught:?}");
        assert!(caught.changes[0].contains("left unmoved"), "{caught:?}");
        assert!(caught.changes[0].contains("; next: git -C"), "{caught:?}");
    }

    #[test]
    fn a_refused_switch_leaves_the_branch_unmoved() {
        let world = World::new("merging");
        git(&world.tree, &["branch", "side", "main"]);
        git(&world.tree, &["checkout", "-q", "side"]);
        commit(&world.tree, "side-file");
        git(&world.tree, &["checkout", "-q", BRANCH]);
        git(
            &world.tree,
            &["merge", "-q", "--no-commit", "--no-ff", "side"],
        );
        let caught = world.run();
        assert_eq!(world.tip(), world.old);
        assert!(caught.changes[0].contains("left unmoved"), "{caught:?}");
        // git's own spelling of the path: macOS resolves `/tmp`.
        let tree = git(&world.tree, &["rev-parse", "--show-toplevel"]);
        let next = format!("; next: git -C {} status", shell_quote(&tree));
        assert!(caught.changes[0].ends_with(&next), "{caught:?}");
        git(&world.tree, &["rev-parse", "--verify", "MERGE_HEAD"]);
    }

    #[test]
    fn a_narrow_fetch_refspec_still_brings_the_branch() {
        let world = World::new("refspec");
        git(
            &world.node,
            &[
                "config",
                "remote.origin.fetch",
                "+refs/heads/main:refs/remotes/origin/main",
            ],
        );
        world.run();
        assert_eq!(world.tip(), world.pushed);
    }

    #[test]
    fn an_unreachable_origin_is_warned_and_the_last_fetched_ref_used() {
        let world = World::new("unreachable");
        git(&world.node, &["fetch", "-q", "origin"]);
        git(
            &world.node,
            &["remote", "set-url", "origin", "/no/such/repository"],
        );
        let caught = world.run();
        assert_eq!(caught.changes.len(), 2, "{caught:?}");
        assert!(caught.changes[0].contains("could not fetch"), "{caught:?}");
        assert_eq!(world.tip(), world.pushed);
    }

    #[test]
    fn no_origin_or_no_branch_there_is_silent() {
        let world = World::new("absent");
        git(&world.node, &["push", "-q", "origin", "--delete", BRANCH]);
        assert_eq!(world.run(), CatchUp::default());
        git(&world.node, &["remote", "remove", "origin"]);
        assert_eq!(world.run_until(&|| false), (CatchUp::default(), Vec::new()));
        assert_eq!(world.tip(), world.old);
    }

    #[test]
    fn a_pending_stop_writes_nothing() {
        let world = World::new("stopped");
        assert_eq!(world.run_until(&|| true), (CatchUp::default(), Vec::new()));
        assert_eq!(world.tip(), world.old);
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_post_checkout_hook_does_not_stop_the_set_aside() {
        use std::os::unix::fs::PermissionsExt;
        let world = World::new("hook");
        std::fs::write(world.tree.join("unsaved"), "x").expect("dirty");
        let hooks = world.node.join("hooks");
        std::fs::create_dir(&hooks).expect("hooks");
        let hook = hooks.join("post-checkout");
        std::fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("hook");
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        git(
            &world.node,
            &["config", "core.hooksPath", hooks.to_str().expect("utf8")],
        );
        let caught = world.run();
        world.assert_set_aside(&caught);
        assert_eq!(world.tip(), world.pushed);
    }

    #[test]
    fn a_holder_whose_directory_is_gone_is_not_called_detached() {
        let world = World::new("gone");
        commit(&world.tree, "own");
        let own = world.tip();
        std::fs::remove_dir_all(&world.tree).expect("remove");
        let caught = world.run();
        assert_eq!(world.tip(), own, "{caught:?}");
        assert_eq!(caught.changes.len(), 1, "{caught:?}");
        assert!(caught.changes[0].contains("could not detach"), "{caught:?}");
        assert!(!caught.changes[0].contains("left detached"), "{caught:?}");
        let next = format!(
            ": its worktree's directory is gone; next: git -C {} worktree list",
            shell_quote(&world.node.to_string_lossy())
        );
        assert!(caught.changes[0].ends_with(&next), "{caught:?}");
        let listed = git(&world.node, &["worktree", "list"]);
        assert!(listed.contains("prunable"), "{listed}");
    }

    #[test]
    fn a_branch_only_behind_in_a_gone_worktree_says_so() {
        let world = World::new("gone-behind");
        std::fs::remove_dir_all(&world.tree).expect("remove");
        let caught = world.run();
        assert_eq!(world.tip(), world.old, "{caught:?}");
        assert_eq!(caught.changes.len(), 1, "{caught:?}");
        let why = "left unmoved: its worktree's directory is gone; next: ";
        assert!(caught.changes[0].contains(why), "{caught:?}");
    }

    #[test]
    fn only_a_path_with_no_directory_is_gone() {
        let scratch = short_temp_dir("catch-up-is-gone");
        let file = scratch.join("file");
        std::fs::write(&file, "x").expect("file");
        assert!(!is_gone(&scratch));
        assert!(is_gone(&scratch.join("missing")));
        assert!(is_gone(&file));
        assert!(is_gone(&file.join("under")));
    }
}
