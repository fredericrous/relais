use crate::programme::par::PARALLEL;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::super::{ledger_path, reclaim, Action, Host, Outcome, Refusal, Report};
use super::*;
use crate::programme::reap::{Out, Real};
use crate::programme::repos::tests::sh;
use crate::programme::repos::{origin_of, Absent, Entry as Listed, Listing};

/// The real tools, but an `lsof` that names `open`, or fails.
struct Probes {
    open: Result<Vec<PathBuf>, ()>,
}

impl Runner for Probes {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, String> {
        if program != "lsof" {
            return Real.run(program, args, cwd, wall);
        }
        let files = self.open.as_ref().map_err(|()| "timed out".to_string())?;
        let names: String = files
            .iter()
            .map(|f| format!("n{}\n", f.display()))
            .collect();
        Ok(Out {
            code: 0,
            stdout: format!("p1\nn/\np4242\n{names}"),
            stderr: String::new(),
        })
    }
}

static QUIET: Quiet = Quiet;

/// The real tools, but an `lsof` that finds nothing.
struct Quiet;

impl Runner for Quiet {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, String> {
        Probes {
            open: Ok(Vec::new()),
        }
        .run(program, args, cwd, wall)
    }
}

struct World {
    _temp: greenlift_core::test_support::TempDir,
    base: PathBuf,
    root: PathBuf,
    state: PathBuf,
    gate: gitgate::Gate,
}

/// An origin and its checkout `alpha`, idle, that every gate clears.
fn world() -> World {
    let temp = greenlift_core::test_support::short_temp_dir("repo-gates");
    let base = canonical(&temp);
    let world = World {
        _temp: temp,
        root: base.join("root"),
        state: base.join("state"),
        gate: gitgate::Gate::new(4),
        base,
    };
    std::fs::create_dir(&world.root).expect("root");
    world.checkout("alpha");
    world
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("dir");
    std::fs::write(path, text).expect("write");
}

/// Moves the checkout's last use two days back.
fn age(path: &Path) {
    let two_days = std::time::SystemTime::now() - Duration::from_secs(48 * 3600);
    std::fs::File::options()
        .append(true)
        .open(path.join(".git/logs/HEAD"))
        .and_then(|file| file.set_modified(two_days))
        .expect("age");
}

fn commit(path: &Path, file: &str, text: &str) -> String {
    write(&path.join(file), text);
    sh(path, &["add", "-f", file]);
    sh(path, &["commit", "-q", "-m", file]);
    sh(path, &["rev-parse", "HEAD"])
}

const MAP: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-01\"\n+++\n## Destination\nx\n";

fn ticket(status: &str, more: &str) -> String {
    format!("+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"{status}\"\n{more}+++\n# T\n")
}

impl World {
    fn origin(&self, name: &str) -> PathBuf {
        self.base.join(format!("{name}.git"))
    }

    fn checkout(&self, name: &str) -> PathBuf {
        let origin = self.origin(name);
        let origin = origin.to_string_lossy();
        sh(&self.base, &["init", "-q", "--bare", "-b", "main", &origin]);
        sh(&self.root, &["clone", "-q", &origin, name]);
        let path = self.root.join(name);
        sh(&path, &["checkout", "-q", "-B", "main"]);
        write(
            &path.join(".gitignore"),
            "node_modules/\ndist/\n.env\nnotes/\n",
        );
        sh(&path, &["add", ".gitignore"]);
        commit(&path, "a.txt", "a");
        sh(&path, &["push", "-q", "-u", "origin", "main"]);
        age(&path);
        path
    }

    fn alpha(&self) -> PathBuf {
        self.root.join("alpha")
    }

    /// Commits the programme `p` of `repo`, one file each, and pushes it.
    fn programme(&self, repo: &str, files: &[(&str, &str)]) {
        let path = self.root.join(repo);
        for (name, text) in files {
            commit(&path, &format!("docs/programmes/p/{name}.md"), text);
        }
        sh(&path, &["push", "-q", "origin", "main"]);
        age(&path);
    }

    fn checkouts<'a>(&'a self, probes: &'a dyn Runner) -> Checkouts<'a> {
        let mut found = Checkouts::new(probes, &self.gate, &self.root, &self.state, &self.base);
        found.link_dirs = vec![self.base.join("bin")];
        found
    }

    fn gated(&self) -> Gated {
        self.checkouts(&QUIET)
            .gate(&Action::RemoveCheckout(self.alpha()), Effects::DryRun)
    }

    #[track_caller]
    fn kept(&self, why: &str) {
        match self.gated() {
            Gated::Kept(said) => assert!(said.contains(why), "{said:?} lacks {why:?}"),
            other => panic!("not kept for {why:?}: {other:?}"),
        }
    }

    #[track_caller]
    fn clear(&self) {
        let gated = self.gated();
        assert!(matches!(gated, Gated::Clear(Some(_))), "{gated:?}");
    }

    fn remove(&self) -> Result<(), Refusal> {
        let checkouts = self.checkouts(&QUIET);
        let gated = checkouts.gate(&Action::RemoveCheckout(self.alpha()), Effects::Write);
        assert!(matches!(gated, Gated::Clear(_)), "{gated:?}");
        checkouts.execute(&self.alpha())
    }

    fn repos(&self) -> Repos {
        Repos::in_state_dir(&self.state)
    }

    fn absent(&self) -> Absent {
        self.repos()
            .absent(&self.root)
            .expect("read")
            .pop()
            .expect("one absent")
    }

    fn clone_back(&self) {
        let absent = self.absent();
        let held = self
            .repos()
            .hold(&absent.path)
            .expect("lock")
            .expect("free");
        clone::clone_back(
            &self.repos(),
            &held,
            &absent,
            (&greenlift_core::disk::StatvfsProbe, 0),
        )
        .expect("clones");
    }

    fn claim(&self, id: &str) {
        self.claim_at(id, crate::programme::claim::now_unix());
    }

    fn claim_at(&self, id: &str, now: i64) {
        let store = crate::programme::claim::Store::in_state_dir(&self.state);
        let key = crate::programme::claim::ClaimKey {
            repo_key: crate::programme::claim::repo_key(&self.alpha().join(".git")),
            slug: "p".into(),
        };
        store
            .lock(&key, Duration::from_secs(1), now)
            .expect("lock")
            .claim_work(
                id,
                "s1",
                "alpha",
                crate::programme::claim::Contest::Refuse,
                now,
            )
            .expect("claim");
    }
}

#[test]
fn an_idle_checkout_whose_work_is_on_origin_is_cleared() {
    world().clear();
}

#[test]
fn a_checkout_used_today_is_kept() {
    let world = world();
    let plan = |world: &World| {
        world
            .checkouts(&QUIET)
            .plan(CheckoutSource::Whole, &|| false)
            .expect("plan")
    };
    assert_eq!(plan(&world).steps.len(), 1);
    // A session that spoke there, or in a worktree of it.
    let project = world
        .base
        .join(".claude/projects")
        .join(format!("{}-wt-x", encoded(&world.alpha())));
    write(&project.join("s.jsonl"), "{}");
    let kept = plan(&world);
    assert_eq!(kept.steps, []);
    assert_eq!(kept.kept[0].outcome, Outcome::Kept("used 0 h ago".into()));
}

/// Commits in the checkout while its size is measured, after the proof.
struct CommitsDuringDu(PathBuf);

impl Runner for CommitsDuringDu {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, String> {
        if program == "du" && self.0.join(".git").exists() && !self.0.join("late.txt").exists() {
            commit(&self.0, "late.txt", "late");
        }
        QUIET.run(program, args, cwd, wall)
    }
}

#[test]
fn a_commit_made_after_the_proof_is_never_the_baseline() {
    let world = world();
    let alpha = world.alpha();
    let late = CommitsDuringDu(alpha.clone());
    let checkouts = world.checkouts(&late);
    let gated = checkouts.gate(&Action::RemoveCheckout(alpha.clone()), Effects::Write);
    assert!(matches!(gated, Gated::Clear(_)), "{gated:?}");
    assert_eq!(
        checkouts.execute(&alpha),
        Err(Refusal::Kept("a ref moved meanwhile".into()))
    );
    assert!(alpha.join("late.txt").exists());
}

#[test]
fn a_checkout_goes_by_hand_only_when_it_is_confirmed() {
    let world = world();
    let mut checkouts = world.checkouts(&QUIET);
    checkouts.removals = Removals::NotConfirmed;
    let whole = Action::RemoveCheckout(world.alpha());
    let gated = checkouts.gate(&whole, Effects::Write);
    assert!(
        matches!(gated, Gated::Unconfirmed(bytes) if bytes > 0),
        "{gated:?}"
    );
    assert!(checkouts.execute(&world.alpha()).is_err());
    assert!(world.alpha().exists());
    assert!(matches!(
        checkouts.gate(&whole, Effects::DryRun),
        Gated::Clear(_)
    ));
}

#[test]
fn a_checkout_whose_lenders_cannot_be_read_keeps_every_other() {
    let world = world();
    sh(
        &world.root,
        &["clone", "-q", &world.alpha().to_string_lossy(), "beta"],
    );
    let alternates = world.root.join("beta/.git/objects/info/alternates");
    std::fs::create_dir_all(&alternates).expect("a directory where a file belongs");
    let gated = world
        .checkouts(&QUIET)
        .gate(&Action::RemoveCheckout(world.alpha()), Effects::Write);
    assert!(
        matches!(&gated, Gated::Unknown(why) if why.contains("alternates")),
        "{gated:?}"
    );
}

#[test]
fn a_clone_that_borrows_its_objects_keeps_it() {
    let world = world();
    sh(&world.root, &["clone", "-q", "--shared", "alpha", "beta"]);
    world.kept("a clone outside it leads into it");
    // git also reads a store named from `.git/objects`.
    write(
        &world.root.join("beta/.git/objects/info/alternates"),
        "../../../alpha/.git/objects\n",
    );
    world.kept("a clone outside it leads into it");
}

#[test]
fn a_repository_committed_inside_it_keeps_it() {
    let world = world();
    let alpha = world.alpha();
    let nested = alpha.join("nested");
    sh(
        &world.root,
        &[
            "clone",
            "-q",
            &alpha.to_string_lossy(),
            &nested.to_string_lossy(),
        ],
    );
    sh(&nested, &["switch", "-qc", "only-here"]);
    commit(&nested, "mine.txt", "only here");
    sh(&nested, &["switch", "-q", "main"]);
    sh(&alpha, &["add", "nested"]);
    sh(&alpha, &["commit", "-qm", "nested"]);
    sh(&alpha, &["push", "-q", "origin", "main"]);
    age(&alpha);
    world.kept("nested is a repository of its own");
    // One that was never cloned here, with a file git does not list.
    std::fs::remove_dir_all(&nested).expect("remove");
    std::fs::create_dir(&nested).expect("the empty directory of a submodule");
    age(&alpha);
    world.clear();
    write(&nested.join("notes.txt"), "mine");
    world.kept("nested");
}

#[test]
fn git_lfs_objects_keep_it() {
    let world = world();
    write(&world.alpha().join(".git/lfs/objects/ab/cd/abcd"), "x");
    world.kept("git-lfs");
}

#[test]
fn copies_not_put_back_yet_keep_it() {
    let world = world();
    world
        .repos()
        .update(|repos| {
            repos.entry(world.alpha()).or_default().removed = Some(Removed::default());
        })
        .expect("listed");
    world.kept("not put back yet");
}

#[test]
fn a_symlink_that_leads_into_it_keeps_it() {
    let world = world();
    std::os::unix::fs::symlink("alpha", world.root.join("alias")).expect("symlink");
    world.kept("symlink");
    std::fs::remove_file(world.root.join("alias")).expect("remove");
    world.clear();
    let scope = world.base.join("bin/@scope");
    std::fs::create_dir_all(&scope).expect("dir");
    std::os::unix::fs::symlink(world.alpha().join("a.txt"), scope.join("a")).expect("symlink");
    world.kept("symlink");
}

#[test]
fn an_open_file_keeps_it_and_so_does_a_probe_that_fails() {
    let world = world();
    let gate = |probes: &Probes| {
        world
            .checkouts(probes)
            .gate(&Action::RemoveCheckout(world.alpha()), Effects::DryRun)
    };
    let open = Probes {
        open: Ok(vec![world.alpha().join("a.txt")]),
    };
    assert_eq!(gate(&open), Gated::Kept("pid 4242 is using it".into()));
    // A sibling whose name starts the same is another checkout.
    let sibling = Probes {
        open: Ok(vec![world.root.join("alpha-wt/a.txt")]),
    };
    assert!(matches!(gate(&sibling), Gated::Clear(_)));
    let blind = Probes { open: Err(()) };
    assert_eq!(gate(&blind), Gated::Unknown("lsof: timed out".into()));
}

#[test]
fn a_checkout_no_clone_can_replace_is_kept() {
    let world = world();
    let alpha = world.alpha();
    let set = |url: &str| sh(&alpha, &["remote", "set-url", "origin", url]);
    set("../alpha.git");
    world.kept("relative");
    set(&world.root.join("beta").to_string_lossy());
    world.kept("same root");
    sh(&alpha, &["remote", "remove", "origin"]);
    world.kept("no origin");
}

#[test]
fn an_origin_that_does_not_answer_is_unknown() {
    let world = world();
    std::fs::rename(world.origin("alpha"), world.base.join("gone")).expect("rename");
    let gated = world.gated();
    assert!(
        matches!(&gated, Gated::Unknown(why) if why.starts_with("fetch")),
        "{gated:?}"
    );
}

#[test]
fn a_linked_worktree_or_a_no_sweep_marker_keeps_it() {
    let world = world();
    let linked = world.base.join("linked");
    sh(
        &world.alpha(),
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &linked.to_string_lossy(),
        ],
    );
    world.kept("1 linked worktree");
    // Its directory is gone, and its entry is not.
    std::fs::remove_dir_all(&linked).expect("remove");
    world.kept("1 linked worktree");
    sh(&world.alpha(), &["worktree", "prune"]);
    write(&world.alpha().join(".no-sweep"), "");
    world.kept(".no-sweep");
}

#[test]
fn uncommitted_work_keeps_it() {
    let world = world();
    let alpha = world.alpha();
    write(&alpha.join("new.txt"), "new");
    world.kept("new.txt");
    std::fs::remove_file(alpha.join("new.txt")).expect("remove");
    write(&alpha.join("a.txt"), "edited");
    world.kept("a.txt");
    // Git no longer reports the edit.
    sh(&alpha, &["update-index", "--skip-worktree", "a.txt"]);
    world.kept("git does not watch a.txt");
    sh(&alpha, &["update-index", "--no-skip-worktree", "a.txt"]);
    sh(&alpha, &["update-index", "--assume-unchanged", "a.txt"]);
    world.kept("git does not watch a.txt");
    sh(&alpha, &["update-index", "--no-assume-unchanged", "a.txt"]);
    sh(&alpha, &["checkout", "-q", "--", "a.txt"]);
    world.clear();
    write(&alpha.join(".git/MERGE_HEAD"), "x");
    world.kept("MERGE_HEAD");
}

#[test]
fn a_stash_keeps_it() {
    let world = world();
    write(&world.alpha().join("a.txt"), "edited");
    sh(&world.alpha(), &["stash", "push", "-q"]);
    world.kept("stash");
}

#[test]
fn an_ignored_file_that_cannot_be_rebuilt_keeps_it() {
    let world = world();
    let alpha = world.alpha();
    write(&alpha.join("node_modules/x/.env"), "a package's own");
    write(&alpha.join("dist/out.js"), "x");
    world.clear();
    write(&alpha.join(".env"), "SECRET=1");
    world.kept(".env is ignored and only here");
    std::fs::remove_file(alpha.join(".env")).expect("remove");
    write(&alpha.join("dist/.env.local"), "SECRET=1");
    world.kept("dist/.env.local is ignored and only here");
    std::fs::remove_file(alpha.join("dist/.env.local")).expect("remove");
    // A `gh-pages` checkout, say.
    write(
        &alpha.join("dist/site/.git/HEAD"),
        "ref: refs/heads/gh-pages",
    );
    world.kept("dist/site/.git is ignored and only here");
    std::fs::remove_dir_all(alpha.join("dist/site")).expect("remove");
    write(&alpha.join("notes/a.md"), "x");
    world.kept("notes/ is ignored and only here");
}

#[test]
fn a_waiting_follow_up_keeps_it() {
    let world = world();
    let inbox = world.alpha().join(".git/greenharness/inbox.md");
    write(&inbox, "\n");
    world.clear();
    write(&inbox, "2026-12-01 abc fix it\n");
    world.kept("inbox.md");
}

#[test]
fn config_hooks_and_excludes_of_its_own_keep_it() {
    let world = world();
    let alpha = world.alpha();
    sh(&alpha, &["config", "greengate.mode", "rnd"]);
    world.clear();
    sh(&alpha, &["config", "user.email", "me@example.invalid"]);
    world.kept("user.email");
    sh(&alpha, &["config", "--unset", "user.email"]);
    let hook = alpha.join(".git/hooks/post-checkout");
    write(&hook, "#!/bin/sh\necho mine\n");
    world.kept("post-checkout");
    write(&hook, "#!/bin/sh\n# git-templates hook shim v2\n");
    world.clear();
    write(&alpha.join(".git/info/exclude"), "# a comment\nmine/\n");
    world.kept("exclude");
}

#[test]
fn a_commit_origin_lacks_keeps_it() {
    let world = world();
    let alpha = world.alpha();
    sh(&alpha, &["checkout", "-q", "-b", "side"]);
    commit(&alpha, "b.txt", "b");
    sh(&alpha, &["checkout", "-q", "main"]);
    age(&alpha);
    world.kept("origin lacks 1 commit(s) of side");
    sh(&alpha, &["branch", "-q", "-D", "side"]);
    world.clear();
    sh(&alpha, &["tag", "-a", "v1", "-m", "v1"]);
    world.kept("origin lacks refs/tags/v1");
    sh(&alpha, &["push", "-q", "origin", "v1"]);
    world.clear();
    // A detached HEAD that no ref names.
    sh(&alpha, &["checkout", "-q", "--detach"]);
    commit(&alpha, "c.txt", "c");
    age(&alpha);
    world.kept("origin lacks 1 commit(s) of HEAD");
}

#[test]
fn a_squash_merged_branch_does_not_keep_it_and_an_open_one_does() {
    let world = world();
    let alpha = world.alpha();
    sh(&alpha, &["checkout", "-q", "-b", "side"]);
    commit(&alpha, "b.txt", "b");
    sh(&alpha, &["push", "-q", "origin", "side"]);
    sh(&alpha, &["checkout", "-q", "main"]);
    age(&alpha);
    world.kept("side is on origin and not merged");
    // As a forge leaves it: the branch gone, the pull request's head kept.
    let head = sh(&alpha, &["rev-parse", "side"]);
    let origin = world.origin("alpha");
    sh(&origin, &["update-ref", "refs/pull/1/head", &head]);
    sh(&origin, &["update-ref", "-d", "refs/heads/side"]);
    // Another's pull request, which this checkout never fetched.
    let other = world.base.join("other");
    sh(
        &world.base,
        &["clone", "-q", &origin.to_string_lossy(), "other"],
    );
    let theirs = commit(&other, "z.txt", "z");
    sh(&other, &["push", "-q", "origin", "HEAD:refs/pull/2/head"]);
    assert_ne!(theirs, head);
    world.clear();
}

#[test]
fn work_on_a_programme_keeps_it() {
    let world = world();
    world.programme(
        "alpha",
        &[
            ("map", MAP),
            ("t1", &ticket("open", "")),
            ("t2", &ticket("closed", "")),
        ],
    );
    world.kept("p/t1 is ready");
    world.programme(
        "alpha",
        &[("t1", &ticket("open", "due = \"2999-01-02\"\n"))],
    );
    world.clear();
    world.programme(
        "alpha",
        &[(
            "t1",
            &(ticket("open", "") + "## Handoff\n\nheld: waiting\n"),
        )],
    );
    world.kept("p/t1 is held");
    world.programme(
        "alpha",
        &[
            ("t1", &ticket("open", "")),
            (
                "map",
                &MAP.replace("approved\"\napproved = \"2026-12-01\"", "proposed\""),
            ),
        ],
    );
    world.clear();
    world.claim("t1");
    world.kept("a session works p/t1");
}

#[test]
fn a_map_elsewhere_keeps_the_repository_it_names() {
    let world = world();
    world.checkout("beta");
    world.programme(
        "beta",
        &[
            ("map", MAP),
            ("t1", &ticket("open", "repos = [\"beta\", \"alpha\"]\n")),
        ],
    );
    world.kept("p/t1 is ready");
    world.programme("beta", &[("t1", &ticket("closed", ""))]);
    world.clear();
    world.programme("alpha", &[("t9", &ticket("open", ""))]);
    world.programme(
        "beta",
        &[(
            "map",
            &MAP.replace(
                "+++\n## D",
                "pause = { reason = \"w\", until = \"alpha:p/t9\" }\n+++\n## D",
            ),
        )],
    );
    world.kept("the pause of p waits on it");
}

#[test]
fn a_judgement_run_at_work_keeps_it() {
    let world = world();
    world.programme("alpha", &[("map", MAP), ("t1", &ticket("closed", ""))]);
    world.clear();
    let key = crate::programme::claim::repo_key(&world.alpha().join(".git"));
    let events =
        crate::programme::drive::programme_dir(&world.state, &key, "p").join("events.json");
    let entry = serde_json::json!({
        "session": "s", "state": "started", "kind": "done", "started_at": 1,
        "pid": std::process::id(),
        "process_start": greenlift_core::procs::start_time(std::process::id()),
    });
    write(
        &events,
        &serde_json::json!({ "events": { "k": entry } }).to_string(),
    );
    world.kept("a judgement run of p is at work");
    write(&events, "not json");
    assert!(matches!(world.gated(), Gated::Unknown(_)));
}

#[test]
fn a_lock_held_elsewhere_keeps_it() {
    let world = world();
    let _held = world.repos().hold(&world.alpha()).expect("lock");
    world.kept("a launch or a clone is using it");
}

#[test]
fn a_removed_checkout_is_recorded_and_comes_back_whole() {
    let world = world();
    let alpha = world.alpha();
    world.programme(
        "alpha",
        &[
            ("map", MAP),
            ("t1", &ticket("open", "due = \"2999-01-02\"\n")),
        ],
    );
    sh(&alpha, &["config", "greengate.mode", "rnd"]);
    sh(&alpha, &["config", "branch.main.description", "mine"]);
    write(&alpha.join(".greenlift/.gitignore"), "*\n");
    write(&alpha.join(".greenlift/tasks/1.json"), "{}");
    // A candidate no remote has: it is saved, so it holds nothing back.
    sh(&alpha, &["checkout", "-q", "--detach"]);
    let candidate = commit(&alpha, "c.txt", "candidate");
    sh(
        &alpha,
        &["update-ref", "refs/greenlift/runs/r1", &candidate],
    );
    sh(&alpha, &["checkout", "-q", "main"]);
    age(&alpha);
    let head = sh(&alpha, &["rev-parse", "HEAD"]);

    world.remove().expect("removed");

    assert!(!alpha.exists() && !beside(&alpha, REMOVING).exists());
    let removed = world.absent().removed;
    assert_eq!(removed.head, head);
    assert_eq!(removed.programmes, ["p"]);
    assert!(removed.driven && removed.bytes > Some(0));
    assert_eq!(
        removed.wake.map(|day| day.to_string()).as_deref(),
        Some("2999-01-02")
    );

    world.clone_back();
    assert_eq!(
        sh(&alpha, &["show", "refs/greenlift/runs/r1:c.txt"]),
        "candidate"
    );
    assert_eq!(sh(&alpha, &["config", "greengate.mode"]), "rnd");
    assert_eq!(sh(&alpha, &["config", "branch.main.description"]), "mine");
    assert!(alpha.join(".greenlift/tasks/1.json").exists());
    assert_eq!(listing(&world.repos().bundles()), Ok(Vec::new()));
}

#[test]
fn what_changes_after_the_gates_puts_the_checkout_back() {
    let world = world();
    world.programme(
        "alpha",
        &[
            (
                "map",
                &MAP.replace("approved\"\napproved = \"2026-12-01\"", "proposed\""),
            ),
            ("t1", &ticket("open", "")),
        ],
    );
    let alpha = world.alpha();
    let checkouts = world.checkouts(&QUIET);
    let action = Action::RemoveCheckout(alpha.clone());
    let attempt = |change: &dyn Fn()| {
        let gated = checkouts.gate(&action, Effects::Write);
        assert!(matches!(gated, Gated::Clear(_)), "{gated:?}");
        change();
        let refused = checkouts.execute(&alpha);
        assert!(alpha.join("a.txt").exists(), "it is back at its path");
        assert!(world.repos().absent(&world.root).expect("read").is_empty());
        refused
    };
    let refusal = attempt(&|| write(&alpha.join("late.txt"), "late"));
    assert!(matches!(refusal, Err(Refusal::Kept(why)) if why.contains("late.txt")));
    std::fs::remove_file(alpha.join("late.txt")).expect("remove");
    let refusal = attempt(&|| {
        sh(&alpha, &["branch", "late"]);
    });
    assert_eq!(refusal, Err(Refusal::Kept("a ref moved meanwhile".into())));
    sh(&alpha, &["branch", "-D", "late"]);
    // Neither moves a ref nor shows in a status.
    let linked = world.base.join("linked");
    let linked = linked.to_string_lossy();
    let refusal = attempt(&|| {
        sh(&alpha, &["worktree", "add", "-q", "--detach", &linked]);
    });
    assert!(matches!(refusal, Err(Refusal::Kept(why)) if why.contains("linked worktree")));
    sh(&alpha, &["worktree", "remove", &linked]);
    let inbox = alpha.join(".git/greenharness/inbox.md");
    let refusal = attempt(&|| write(&inbox, "2026-12-23 s1 a follow-up"));
    assert!(matches!(refusal, Err(Refusal::Kept(why)) if why.contains("holds notes")));
    std::fs::remove_file(&inbox).expect("remove");
    let refusal = attempt(&|| world.claim("t1"));
    assert_eq!(refusal, Err(Refusal::Kept("a session took p/t1".into())));
}

/// A pass may last minutes: a claim is read at its own time, not the pass's.
#[test]
fn a_claim_taken_long_after_the_pass_began_keeps_the_checkout() {
    let world = world();
    let proposed = MAP.replace("approved\"\napproved = \"2026-12-01\"", "proposed\"");
    world.programme("alpha", &[("map", &proposed), ("t1", &ticket("open", ""))]);
    let alpha = world.alpha();
    let time = std::cell::Cell::new(crate::programme::claim::now_unix());
    let clock = || time.get();
    let mut checkouts = world.checkouts(&QUIET);
    checkouts.clock = &clock;
    let gated = checkouts.gate(&Action::RemoveCheckout(alpha.clone()), Effects::Write);
    assert!(matches!(gated, Gated::Clear(_)), "{gated:?}");
    time.set(time.get() + 600);
    world.claim_at("t1", time.get());
    assert_eq!(
        checkouts.execute(&alpha),
        Err(Refusal::Kept("a session took p/t1".into()))
    );
    assert!(alpha.join("a.txt").exists());
}

#[test]
fn a_claim_taken_after_the_gates_keeps_the_build_output() {
    let world = world();
    let proposed = MAP.replace("approved\"\napproved = \"2026-12-01\"", "proposed\"");
    world.programme("alpha", &[("map", &proposed), ("t1", &ticket("open", ""))]);
    let alpha = world.alpha();
    commit(&alpha, "package-lock.json", "{}");
    sh(&alpha, &["push", "-q", "origin", "main"]);
    age(&alpha);
    write(&alpha.join("node_modules/x/i.js"), "x");
    let checkouts = world.checkouts(&QUIET);
    let clean = Action::CleanCheckout(alpha.clone());
    let gated = checkouts.gate(&clean, Effects::Write);
    assert!(matches!(gated, Gated::Clear(_)), "{gated:?}");
    world.claim("t1");
    assert_eq!(
        checkouts.execute(&alpha),
        Err(Refusal::Kept("a session took p/t1".into()))
    );
    assert!(alpha.join("node_modules/x/i.js").exists());
}

#[test]
fn the_output_of_an_idle_checkout_goes_and_the_rest_stays() {
    let world = world();
    let alpha = world.alpha();
    let clean = Action::CleanCheckout(alpha.clone());
    assert_eq!(
        world.checkouts(&QUIET).gate(&clean, Effects::Write),
        Gated::Nothing
    );
    write(&alpha.join("node_modules/x/i.js"), "x");
    assert_eq!(
        world.checkouts(&QUIET).gate(&clean, Effects::Write),
        Gated::Nothing,
        "no lockfile brings it back"
    );
    write(&alpha.join("package-lock.json"), "{}");
    write(&alpha.join("dist/out.js"), "x");
    write(&alpha.join(".env"), "SECRET=1");
    let checkouts = world.checkouts(&QUIET);
    assert!(matches!(
        checkouts.gate(&clean, Effects::Write),
        Gated::Clear(Some(bytes)) if bytes > 0
    ));
    checkouts.execute(&alpha).expect("cleaned");
    assert!(!alpha.join("node_modules").exists());
    assert!(alpha.join(".env").exists() && alpha.join("dist/out.js").exists());
}

#[test]
fn a_deletion_cut_short_is_finished_by_the_next_pass() {
    let world = world();
    let alpha = world.alpha();
    age(&alpha);
    let trash = alpha.join(".git/greenlift-trash");
    write(&trash.join("x/i.js"), "half of a node_modules");
    let checkouts = world.checkouts(&QUIET);
    let gated = checkouts.gate(&Action::CleanCheckout(alpha.clone()), Effects::Write);
    assert!(matches!(gated, Gated::Clear(_)), "{gated:?}");
    checkouts.execute(&alpha).expect("cleaned");
    assert!(!trash.exists());
}

/// A machine that is short of `need` bytes until one checkout went.
struct Short<'a> {
    checkouts: Checkouts<'a>,
    free: std::cell::Cell<u64>,
    gated: std::cell::Cell<usize>,
}

impl Host for Short<'_> {
    fn free(&self) -> Option<u64> {
        Some(self.free.get())
    }
    fn plan(&self, source: Source, stop: &dyn Fn() -> bool) -> Result<Plan, String> {
        match source {
            Source::Repository => self.checkouts.plan(CheckoutSource::Whole, stop),
            Source::WorktreeTarget | Source::ToolCache | Source::Tmp | Source::RepoOutput => {
                Ok(Plan::default())
            }
        }
    }
    fn holder(&self, _path: &Path) -> Result<Option<u32>, String> {
        Ok(None)
    }
    fn gate(&self, action: &Action, effects: Effects) -> Gated {
        self.gated.set(self.gated.get() + 1);
        self.checkouts.gate(action, effects)
    }
    fn execute(&self, action: &Action) -> Result<(), Refusal> {
        let Action::RemoveCheckout(path) = action else {
            return Err(Refusal::Failed("unexpected".into()));
        };
        self.checkouts.execute(path)?;
        self.free.set(100);
        Ok(())
    }
}

fn short_pass(world: &World, effects: Effects) -> (Report, usize) {
    let host = Short {
        checkouts: world.checkouts(&QUIET),
        free: std::cell::Cell::new(0),
        gated: std::cell::Cell::new(0),
    };
    let report = reclaim(&host, 100, effects, &ledger_path(&world.state), &|_| false);
    (report, host.gated.get())
}

#[test]
fn the_oldest_checkout_goes_first_and_no_gate_runs_past_the_target() {
    let world = world();
    let beta = world.checkout("beta");
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(90 * 3600);
    std::fs::File::options()
        .append(true)
        .open(beta.join(".git/logs/HEAD"))
        .and_then(|file| file.set_modified(long_ago))
        .expect("age");
    let (dry, _) = short_pass(&world, Effects::DryRun);
    assert_eq!(dry.entries[0].outcome, Outcome::WouldFree);
    assert!(beta.exists());
    assert!(!world.state.join("orchestrator/repos.json").exists());

    let (report, gated) = short_pass(&world, Effects::Write);
    assert_eq!(gated, 1);
    assert!(report.ok(), "{report:?}");
    assert!(!beta.exists() && world.alpha().exists());
    let ledger = std::fs::read_to_string(ledger_path(&world.state)).expect("ledger");
    let phases: Vec<&str> = ledger
        .lines()
        .map(|line| {
            if line.contains("intent") {
                "intent"
            } else {
                "done"
            }
        })
        .collect();
    assert_eq!(phases, ["intent", "done"]);
}

#[test]
fn a_kept_checkout_is_no_trouble_and_is_counted_kept() {
    let world = world();
    write(&world.alpha().join(".no-sweep"), "");
    let (report, _) = short_pass(&world, Effects::Write);
    assert!(!report.troubled());
    assert!(!report.ok());
    let lines = report.lines(Effects::Write);
    assert!(lines[1].ends_with("kept (.no-sweep is there)"), "{lines:?}");
    assert!(lines[2].contains("; 1 kept,"), "{lines:?}");
}

#[test]
fn an_unreadable_list_removes_nothing() {
    let world = world();
    write(&world.state.join("orchestrator/repos.json"), "not json");
    let (report, gated) = short_pass(&world, Effects::Write);
    assert_eq!(gated, 0);
    assert!(report.troubled() && world.alpha().exists());
}

#[test]
fn an_entry_survives_a_removal_that_is_refused() {
    let world = world();
    let alpha = world.alpha();
    assert_eq!(
        world
            .repos()
            .refresh(
                &|path| origin_of(&Real, path),
                std::slice::from_ref(&alpha),
                PARALLEL
            )
            .expect("refresh"),
        Listing::Written
    );
    let before: Listed = world.repos().read().expect("read")[&alpha].clone();
    let checkouts = world.checkouts(&QUIET);
    checkouts.gate(&Action::RemoveCheckout(alpha.clone()), Effects::Write);
    write(&beside(&alpha, REMOVING).join("x"), "in the way");
    assert!(matches!(checkouts.execute(&alpha), Err(Refusal::Failed(_))));
    assert_eq!(world.repos().read().expect("read")[&alpha], before);
}
