use super::*;
use crate::programme::reap::tests::{ids, sh, world, World};
use crate::programme::reap::{Out, Real};
use std::time::Duration;

#[derive(Default)]
struct Stub {
    /// lsof reports this pid inside every worktree.
    busy: bool,
    lsof_fails: bool,
    fetch_fails: bool,
    /// On the second `ls-files` call, write this ignored file first.
    write_on_second_listing: Option<PathBuf>,
    listings: std::cell::Cell<u32>,
    /// `git fetch` runs through [`Runner::fetch`], and through `read` alone.
    fetched: std::cell::Cell<u32>,
    read_fetches: std::cell::Cell<u32>,
}

impl Runner for Stub {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, String> {
        let done = |code, stdout: String| {
            Ok(Out {
                code,
                stdout,
                stderr: String::new(),
            })
        };
        match program {
            "lsof" if self.lsof_fails => return done(2, String::new()),
            "lsof" if self.busy => {
                return done(0, format!("p4242\nn{}\n", cwd.display()));
            }
            "lsof" => return done(1, String::new()),
            "watchman" => return Err("no watchman".into()),
            _ => {}
        }
        if self.fetch_fails && args.first() == Some(&"fetch") {
            return done(1, String::new());
        }
        if args.first() == Some(&"ls-files") {
            self.listings.set(self.listings.get() + 1);
            if let (2, Some(path)) = (self.listings.get(), &self.write_on_second_listing) {
                std::fs::write(path, "late\n").expect("late file");
            }
        }
        Real.run(program, args, cwd, wall)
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
        self.run(program, args, cwd, wall)
            .map_err(ReadFailure::Failed)
    }

    fn fetch(&self, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, ReadFailure> {
        self.fetched.set(self.fetched.get() + 1);
        self.read("git", args, cwd, wall)
    }
}

struct Fx {
    w: World,
    sweep: PathBuf,
    keep: PathBuf,
    lock: PathBuf,
    projects: PathBuf,
}

fn fx(name: &str) -> Fx {
    let w = world(name);
    let sweep = w.root.join("sw");
    let keep = w.root.join("keep");
    let lock = w.root.join("lk");
    let projects = w.root.join("projects");
    std::fs::create_dir_all(&projects).expect("projects");
    Fx {
        w,
        sweep,
        keep,
        lock,
        projects,
    }
}

/// A worktree on a pushed `prog/p/<id>`.
fn pushed_tree(fx: &Fx, id: &str) -> PathBuf {
    let path = fx.w.worktree(id);
    sh(
        &path,
        &["push", "origin", &format!("HEAD:refs/heads/prog/p/{id}")],
    );
    path
}

fn now() -> f64 {
    crate::programme::reap::now_secs()
}

fn pass(fx: &Fx, cands: &[&str], effects: Effects, at: f64, stub: &Stub) -> Reaped {
    pass_with(fx, cands, effects, at, stub, &|_| true)
}

fn pass_with(
    fx: &Fx,
    cands: &[&str],
    effects: Effects,
    at: f64,
    stub: &Stub,
    still: &dyn Fn(&str) -> bool,
) -> Reaped {
    pass_full(fx, cands, &[], false, effects, at, stub, still)
}

#[expect(
    clippy::too_many_arguments,
    reason = "a test helper over every knob of the pass"
)]
fn pass_full(
    fx: &Fx,
    cands: &[&str],
    ended: &[&str],
    events_idle: bool,
    effects: Effects,
    at: f64,
    stub: &Stub,
    still: &dyn Fn(&str) -> bool,
) -> Reaped {
    let cands = ids(cands);
    lossless(
        &Request {
            repo_dir: &fx.w.clone,
            slug: "p",
            candidates: &cands,
            ended: &ids(ended),
            events_idle,
            effects,
            interrupted: &|| false,
            sweep_dir: &fx.sweep,
            keep_dir: &fx.keep,
            lock_dir: &fx.lock,
            sweep_running: false,
            projects_dir: Some(&fx.projects),
            now: at,
            still_candidate: still,
        },
        stub,
    )
}

fn idle() -> f64 {
    now() + 3600.0
}

fn kept_because(reaped: &Reaped, needle: &str) {
    assert_eq!(reaped.entries.len(), 1, "{:?}", reaped.entries);
    let line = reaped.entries[0].lines().join(" ");
    assert!(line.contains(needle), "{line}");
    assert!(reaped.removed() == 0, "{line}");
}

#[test]
fn a_clean_pushed_idle_worktree_is_removed_and_its_branch_stays() {
    let f = fx("lossless-ok");
    let path = pushed_tree(&f, "t1");
    std::fs::write(path.join(".gitignore"), ".env\nnode_modules/\n").expect("ignore");
    sh(&path, &["add", ".gitignore"]);
    sh(&path, &["commit", "-m", "ignore"]);
    sh(&path, &["push", "origin", "HEAD:refs/heads/prog/p/t1"]);
    std::fs::write(path.join("AGENTS.md"), "generated\n").expect("agents");
    std::fs::write(path.join(".env"), "SECRET=1\n").expect("env");
    std::fs::create_dir_all(path.join("node_modules/x")).expect("deps");
    std::fs::write(path.join("node_modules/x/i.js"), "x").expect("dep file");
    let done = pass(&f, &["t1"], Effects::Write, idle(), &Stub::default());
    assert_eq!(done.removed(), 1, "{:?}", done.entries);
    assert!(!path.exists());
    assert!(sh(&f.w.clone, &["branch", "--list", "prog/p/t1"]).contains("prog/p/t1"));
    let copy = std::fs::read_dir(&f.keep)
        .expect("keep dir")
        .flatten()
        .next()
        .expect("a copy");
    assert_eq!(
        std::fs::read_to_string(copy.path().join(".env")).expect(".env"),
        "SECRET=1\n"
    );
    assert!(!copy.path().join("node_modules").exists());
    let log = std::fs::read_to_string(f.sweep.join("removed.jsonl")).expect("log");
    assert!(log.contains("greenlift-lossless"), "{log}");
}

#[test]
fn a_dry_run_removes_nothing() {
    let f = fx("lossless-dry");
    let path = pushed_tree(&f, "t1");
    let done = pass(&f, &["t1"], Effects::DryRun, idle(), &Stub::default());
    assert_eq!(done.removed(), 1);
    assert!(path.exists());
    assert!(!f.keep.exists());
}

#[test]
fn a_ticket_that_is_not_a_candidate_is_untouched() {
    let f = fx("lossless-claimed");
    let path = pushed_tree(&f, "t1");
    let done = pass(&f, &[], Effects::Write, idle(), &Stub::default());
    assert!(done.entries.is_empty());
    assert!(path.exists());
}

#[test]
fn an_unpushed_head_is_kept() {
    let f = fx("lossless-unpushed");
    let path = pushed_tree(&f, "t1");
    std::fs::write(path.join("b.txt"), "b\n").expect("write");
    sh(&path, &["add", "b.txt"]);
    sh(&path, &["commit", "-m", "b"]);
    let done = pass(&f, &["t1"], Effects::Write, idle(), &Stub::default());
    kept_because(&done, "not on origin/prog/p/t1");
    assert!(path.exists());
}

#[test]
fn a_dirty_tree_is_kept_but_generated_agent_files_are_not_dirt() {
    let f = fx("lossless-dirty");
    let path = pushed_tree(&f, "t1");
    std::fs::write(path.join("wip.txt"), "w\n").expect("write");
    let done = pass(&f, &["t1"], Effects::Write, idle(), &Stub::default());
    kept_because(&done, "dirty");
    std::fs::remove_file(path.join("wip.txt")).expect("rm");
    std::fs::write(path.join("CLAUDE.md"), "g\n").expect("claude");
    let done = pass(&f, &["t1"], Effects::Write, idle(), &Stub::default());
    assert_eq!(done.removed(), 1, "{:?}", done.entries);
}

#[test]
fn a_process_inside_keeps_it_and_an_unreadable_probe_is_unknown() {
    let f = fx("lossless-busy");
    let path = pushed_tree(&f, "t1");
    let busy = Stub {
        busy: true,
        ..Stub::default()
    };
    kept_because(
        &pass(&f, &["t1"], Effects::Write, idle(), &busy),
        "in use by pid",
    );
    let blind = Stub {
        lsof_fails: true,
        ..Stub::default()
    };
    kept_because(
        &pass(&f, &["t1"], Effects::Write, idle(), &blind),
        "UNKNOWN",
    );
    assert!(path.exists());
}

#[test]
fn the_fetch_goes_through_the_lock_sweep() {
    let f = fx("lossless-routed");
    pushed_tree(&f, "t1");
    let stub = Stub::default();
    let _ = pass(&f, &["t1"], Effects::Write, idle(), &stub);
    assert_eq!(stub.fetched.get(), 1);
    assert_eq!(stub.read_fetches.get(), 1, "only the fetch's own read");
}

#[test]
fn a_failed_fetch_keeps_it_as_unknown() {
    let f = fx("lossless-fetch");
    let path = pushed_tree(&f, "t1");
    let stub = Stub {
        fetch_fails: true,
        ..Stub::default()
    };
    kept_because(
        &pass(&f, &["t1"], Effects::Write, idle(), &stub),
        "fetch failed",
    );
    assert!(path.exists());
}

#[test]
fn head_moved_within_thirty_minutes_keeps_it_and_after_thirty_removes_it() {
    let f = fx("lossless-idle");
    let path = pushed_tree(&f, "t1");
    let young = pass(
        &f,
        &["t1"],
        Effects::Write,
        now() + 29.0 * 60.0,
        &Stub::default(),
    );
    kept_because(&young, "HEAD moved");
    assert!(path.exists());
    let old = pass(
        &f,
        &["t1"],
        Effects::Write,
        now() + 31.0 * 60.0,
        &Stub::default(),
    );
    assert_eq!(old.removed(), 1, "{:?}", old.entries);
}

#[test]
fn a_recent_session_transcript_keeps_it() {
    let f = fx("lossless-session");
    let path = pushed_tree(&f, "t1");
    let dir = f
        .projects
        .join(encoded(&crate::programme::reap::real(&path)));
    std::fs::create_dir_all(&dir).expect("project dir");
    std::fs::write(dir.join("s.jsonl"), "{}\n").expect("transcript");
    // HEAD is idle at +31 min, the transcript was written just now.
    let near = now() + 31.0 * 60.0 - 28.0 * 60.0;
    let seen = pass(&f, &["t1"], Effects::Write, near, &Stub::default());
    assert!(
        seen.entries[0].lines().join(" ").contains("HEAD moved")
            || seen.entries[0]
                .lines()
                .join(" ")
                .contains("a session was seen"),
        "{:?}",
        seen.entries
    );
    assert!(path.exists());
    let later = pass(&f, &["t1"], Effects::Write, idle(), &Stub::default());
    assert_eq!(later.removed(), 1, "{:?}", later.entries);
}

#[test]
fn an_opted_out_worktree_is_kept() {
    let f = fx("lossless-optout");
    let path = pushed_tree(&f, "t1");
    std::fs::write(path.join(".no-sweep"), "").expect("opt out");
    let done = pass(&f, &["t1"], Effects::Write, idle(), &Stub::default());
    assert_eq!(done.removed(), 0, "{:?}", done.entries);
    assert!(path.exists());
}

#[test]
fn a_ticket_claimed_during_the_pass_is_kept() {
    let f = fx("lossless-late-claim");
    let path = pushed_tree(&f, "t1");
    let done = pass_with(
        &f,
        &["t1"],
        Effects::Write,
        idle(),
        &Stub::default(),
        &|_| false,
    );
    kept_because(&done, "claimed during the pass");
    assert!(path.exists());
}

#[test]
fn an_ignored_file_written_after_the_copy_keeps_the_worktree() {
    let f = fx("lossless-late-file");
    let path = pushed_tree(&f, "t1");
    std::fs::write(path.join(".gitignore"), ".env\n.late\n").expect("ignore");
    sh(&path, &["add", ".gitignore"]);
    sh(&path, &["commit", "-m", "ignore"]);
    sh(&path, &["push", "origin", "HEAD:refs/heads/prog/p/t1"]);
    std::fs::write(path.join(".env"), "A=1\n").expect("env");
    let stub = Stub {
        write_on_second_listing: Some(path.join(".late")),
        ..Stub::default()
    };
    let done = pass(&f, &["t1"], Effects::Write, idle(), &stub);
    kept_because(&done, "ignored files changed during the copy");
    assert!(path.exists());
}

#[test]
fn a_locked_worktree_is_kept() {
    let f = fx("lossless-locked");
    let path = pushed_tree(&f, "t1");
    sh(
        &f.w.clone,
        &["worktree", "lock", path.to_str().expect("utf8")],
    );
    let done = pass(&f, &["t1"], Effects::Write, idle(), &Stub::default());
    kept_because(&done, "locked");
    assert!(path.exists());
}

#[cfg(unix)]
#[test]
fn an_unreadable_ignored_file_fails_the_copy_and_keeps_the_worktree() {
    use std::os::unix::fs::PermissionsExt;
    let f = fx("lossless-copy-fails");
    let path = pushed_tree(&f, "t1");
    std::fs::write(path.join(".gitignore"), ".env\n").expect("ignore");
    sh(&path, &["add", ".gitignore"]);
    sh(&path, &["commit", "-m", "ignore"]);
    sh(&path, &["push", "origin", "HEAD:refs/heads/prog/p/t1"]);
    let env = path.join(".env");
    std::fs::write(&env, "A=1\n").expect("env");
    std::fs::set_permissions(&env, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    if std::fs::File::open(&env).is_ok() {
        return; // root reads anything: the copy cannot fail here
    }
    let done = pass(&f, &["t1"], Effects::Write, idle(), &Stub::default());
    std::fs::set_permissions(&env, std::fs::Permissions::from_mode(0o600)).expect("chmod back");
    kept_because(&done, "copy failed");
    assert!(path.exists());
}

#[test]
fn the_transcript_directory_name_replaces_every_non_alphanumeric() {
    assert_eq!(encoded(Path::new("/a_b/c.d e")), "-a-b-c-d-e");
}

#[test]
fn a_hand_written_untracked_agents_file_is_copied_before_it_is_dropped() {
    let f = fx("lossless-agents");
    let path = pushed_tree(&f, "t1");
    std::fs::write(path.join("AGENTS.md"), "mine\n").expect("agents");
    let done = pass(&f, &["t1"], Effects::Write, idle(), &Stub::default());
    assert_eq!(done.removed(), 1, "{:?}", done.entries);
    let copy = std::fs::read_dir(&f.keep)
        .expect("keep dir")
        .flatten()
        .next()
        .expect("a copy");
    assert_eq!(
        std::fs::read_to_string(copy.path().join("AGENTS.md")).expect("kept"),
        "mine\n"
    );
}

fn full(f: &Fx, cands: &[&str], ended: &[&str], idle_events: bool, stub: &Stub) -> Reaped {
    pass_full(
        f,
        cands,
        ended,
        idle_events,
        Effects::Write,
        now(),
        stub,
        &|_| true,
    )
}

#[test]
fn an_ended_ticket_is_removed_while_its_transcript_and_head_are_fresh() {
    let f = fx("lossless-ended");
    let path = pushed_tree(&f, "t1");
    // `now()` is the clock: HEAD moved seconds ago, so the idle guard keeps it.
    kept_because(
        &full(&f, &["t1"], &[], false, &Stub::default()),
        "HEAD moved",
    );
    let done = full(&f, &["t1"], &["t1"], false, &Stub::default());
    assert_eq!(done.removed(), 1, "{:?}", done.entries);
    assert!(!path.exists());
}

#[test]
fn an_ended_ticket_with_a_process_inside_or_unpushed_work_is_kept() {
    let f = fx("lossless-ended-kept");
    let path = pushed_tree(&f, "t1");
    let busy = Stub {
        busy: true,
        ..Stub::default()
    };
    kept_because(&full(&f, &["t1"], &["t1"], false, &busy), "in use by pid");
    std::fs::write(path.join("b.txt"), "b\n").expect("write");
    sh(&path, &["add", "b.txt"]);
    sh(&path, &["commit", "-m", "b"]);
    let done = full(&f, &["t1"], &["t1"], false, &Stub::default());
    kept_because(&done, "not on origin/prog/p/t1");
    assert!(path.exists());
}

fn fold_tree(f: &Fx, name: &str) -> PathBuf {
    let path = f.w.worktree(name);
    sh(&path, &["branch", "-m", &format!("prog/p/{name}")]);
    path
}

#[test]
fn a_pushed_fold_worktree_goes_once_no_event_run_lives() {
    let f = fx("lossless-fold");
    let path = fold_tree(&f, "t1-fold");
    sh(&path, &["push", "origin", "HEAD:refs/heads/prog/p/t1-fold"]);
    let live = full(&f, &[], &[], false, &Stub::default());
    assert!(live.entries.is_empty());
    assert!(path.exists());
    let done = full(&f, &[], &[], true, &Stub::default());
    assert_eq!(done.removed(), 1, "{:?}", done.entries);
    assert!(!path.exists());
}

#[test]
fn a_fold_worktree_with_unpushed_work_is_kept() {
    let f = fx("lossless-fold-unpushed");
    let path = fold_tree(&f, "t1-fold-2");
    std::fs::write(path.join("b.txt"), "b\n").expect("write");
    sh(&path, &["add", "b.txt"]);
    sh(&path, &["commit", "-m", "b"]);
    let done = full(&f, &[], &[], true, &Stub::default());
    assert_eq!(done.removed(), 0, "{:?}", done.entries);
    assert!(path.exists());
}

#[test]
fn a_fold_whose_ticket_runs_or_is_claimed_is_kept() {
    let f = fx("lossless-fold-claimed");
    let path = fold_tree(&f, "t1-fold");
    sh(&path, &["push", "origin", "HEAD:refs/heads/prog/p/t1-fold"]);
    let done = pass_full(
        &f,
        &[],
        &[],
        true,
        Effects::Write,
        now(),
        &Stub::default(),
        &|id| id != "t1",
    );
    kept_because(&done, "its ticket runs or is claimed");
    assert!(path.exists());
}

#[test]
fn a_session_named_fold_is_kept_while_its_ticket_is_claimed() {
    let f = fx("lossless-fold-session");
    let path = fold_tree(&f, "t1-0123abcd-fold");
    let refspec = "HEAD:refs/heads/prog/p/t1-0123abcd-fold";
    sh(&path, &["push", "origin", refspec]);
    let done = pass_full(
        &f,
        &[],
        &[],
        true,
        Effects::Write,
        now(),
        &Stub::default(),
        &|id| id != "t1",
    );
    kept_because(&done, "its ticket runs or is claimed");
    assert!(path.exists());
}

#[test]
fn an_ended_tree_with_only_junk_is_cleaned_and_removed() {
    let tree = fx("lossless-junk");
    let path = pushed_tree(&tree, "t1");
    std::fs::create_dir_all(path.join("app/__pycache__")).expect("mk");
    std::fs::write(path.join("app/__pycache__/a.pyc"), "x").expect("pyc");
    std::fs::create_dir_all(path.join(".venv/lib")).expect("mk");
    std::fs::write(path.join(".venv/lib/x"), "x").expect("venv");
    std::fs::write(path.join(".watchman-cookie-h-1-2"), "x").expect("cookie");
    std::fs::write(path.join("AGENTS.md"), "g\n").expect("agents");
    let done = full(&tree, &["t1"], &["t1"], false, &Stub::default());
    assert_eq!(done.removed(), 1, "{:?}", done.entries);
    assert!(!path.exists());
}

#[test]
fn an_ended_tree_with_a_modified_tracked_file_is_dirty_and_kept() {
    let tree = fx("lossless-held");
    let path = pushed_tree(&tree, "t1");
    std::fs::write(path.join("a.txt"), "changed\n").expect("write");
    std::fs::write(path.join("__pycache__x.pyc"), "x").expect("write");
    let done = full(&tree, &["t1"], &["t1"], false, &Stub::default());
    assert!(
        matches!(done.entries[0].verdict, Verdict::Dirty(2)),
        "{:?}",
        done.entries
    );
    assert!(done.entries[0].lines()[0].starts_with("HELD dirty worktree "));
    assert!(path.exists());
    // A ticket the pass did not read as ended stays an ordinary keep.
    let done = pass(&tree, &["t1"], Effects::Write, idle(), &Stub::default());
    kept_because(&done, "dirty");
}
