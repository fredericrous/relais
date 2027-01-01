//! Unix only: the stubs are shell scripts and the real fetch hangs in `sleep`.
#![cfg(unix)]

use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Instant, SystemTime};

use greenlift_core::procs::Captured;
use greenlift_core::test_support::{short_temp_dir, TempDir};

/// A real repository with a fresh-lock target, and the stub's marker.
struct World {
    _scratch: TempDir,
    repo: PathBuf,
    /// `refs/remotes/origin` of the repository.
    refs: PathBuf,
    /// Written by the stub once it holds its lock.
    taken: PathBuf,
    bin: PathBuf,
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

fn world(tag: &str) -> World {
    let scratch = short_temp_dir(tag);
    let repo = scratch.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    git(&repo, &["init", "-q"]);
    let refs = repo.join(".git/refs/remotes/origin");
    std::fs::create_dir_all(&refs).expect("refs");
    // A lock from before the fetch is not the fetch's: it always stays.
    let old = std::fs::File::create(refs.join("old.lock")).expect("old lock");
    old.set_modified(SystemTime::now() - Duration::from_secs(3600))
        .expect("backdated");
    let bin = scratch.join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    World {
        taken: scratch.join("taken"),
        _scratch: scratch,
        repo,
        refs,
        bin,
    }
}

impl World {
    /// A stub `git`, by path, that takes the ref lock of `chore` and then
    /// runs `rest`.
    #[cfg(unix)]
    fn stub(&self, rest: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let stub = self.bin.join("git");
        std::fs::write(
            &stub,
            format!(
                "#!/bin/sh\ntrap '' TERM INT\ntouch '{}'\necho taken > '{}'\n{rest}\n",
                self.refs.join("chore.lock").display(),
                self.taken.display()
            ),
        )
        .expect("stub");
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("mode");
        stub.display().to_string()
    }

    fn lock(&self) -> bool {
        self.refs.join("chore.lock").exists()
    }

    fn old_lock(&self) -> bool {
        self.refs.join("old.lock").exists()
    }
}

/// Hangs; the stub ignores SIGTERM and SIGINT from its first line, so only
/// a SIGKILL ends it.
const HANGS: &str = "while :; do sleep 1; done";

/// Runs `program fetch` in `world` with its own cancel and signal state;
/// what it returned and the lines it said.
fn run(
    world: &World,
    program: &str,
    wall: Duration,
    cancel: &AtomicBool,
    pending: &dyn Fn() -> Option<Interrupt>,
) -> (Result<Out, ReadFailure>, Vec<String>) {
    let said = Mutex::new(Vec::new());
    let say = |line: String| said.lock().expect("said").push(line);
    let fetched = fetch_with(&Fetch {
        program,
        args: &["fetch", "origin"],
        cwd: &world.repo,
        wall,
        cancel,
        pending,
        say: &say,
    });
    (fetched, said.into_inner().expect("said"))
}

#[cfg(unix)]
#[test]
fn a_fetch_past_its_wall_leaves_no_ref_lock() {
    let world = world("fetch-wall");
    let stub = world.stub(HANGS);
    let started = Instant::now();
    let (fetched, said) = run(
        &world,
        &stub,
        Duration::from_secs(2),
        &AtomicBool::new(false),
        &|| None,
    );
    assert!(
        matches!(fetched, Err(ReadFailure::Failed(_))),
        "{:?}",
        fetched.err()
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(world.taken.exists(), "the stub took the lock");
    assert!(!world.lock(), "{said:?}");
    assert!(world.old_lock());
    assert!(
        said[0].ends_with(": clearing the stopped fetch's ref locks"),
        "{said:?}"
    );
    assert!(said[0].starts_with("greenlift: "), "{said:?}");
    assert!(
        said[1].ends_with(": removed 1 ref lock(s) the stopped fetch left"),
        "{said:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_fetch_that_outlasts_the_grace_leaves_no_ref_lock() {
    let world = world("fetch-grace");
    let stub = world.stub(HANGS);
    let cancel = AtomicBool::new(false);
    let raised = AtomicBool::new(false);
    let pending = || raised.load(Ordering::SeqCst).then_some(Interrupt::Int);
    let (fetched, said) = std::thread::scope(|scope| {
        scope.spawn(|| {
            let deadline = Instant::now() + Duration::from_secs(20);
            while !world.taken.exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            raised.store(true, Ordering::SeqCst);
            cancel.store(true, Ordering::SeqCst);
        });
        run(&world, &stub, Duration::from_secs(60), &cancel, &pending)
    });
    assert_eq!(fetched.err(), Some(ReadFailure::Interrupted));
    assert!(!world.lock(), "{said:?}");
    assert!(world.old_lock());
    assert!(
        said[0].ends_with(": clearing the stopped fetch's ref locks; a repeated signal waits"),
        "{said:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_fetch_that_exits_by_itself_keeps_its_locks_and_says_nothing() {
    let world = world("fetch-own-exit");
    let stub = world.stub("exit 1");
    let (fetched, said) = run(
        &world,
        &stub,
        Duration::from_secs(20),
        &AtomicBool::new(false),
        &|| None,
    );
    assert_eq!(fetched.map(|out| out.code).ok(), Some(1));
    assert!(world.lock(), "git owns the cleanup of its own exit");
    assert!(said.is_empty(), "{said:?}");
}

#[cfg(unix)]
#[test]
fn a_signal_pending_once_the_fetch_exited_sweeps_it() {
    let world = world("fetch-late-signal");
    let stub = world.stub("exit 1");
    let asked = AtomicUsize::new(0);
    // None before the fetch, the signal after it.
    let pending = || (asked.fetch_add(1, Ordering::SeqCst) > 0).then_some(Interrupt::Term);
    let (fetched, said) = run(
        &world,
        &stub,
        Duration::from_secs(20),
        &AtomicBool::new(false),
        &pending,
    );
    assert_eq!(fetched.err(), Some(ReadFailure::Interrupted));
    assert!(!world.lock(), "{said:?}");
}

#[cfg(unix)]
#[test]
fn a_signal_pending_before_the_fetch_starts_none() {
    let world = world("fetch-early-signal");
    let stub = world.stub("exit 0");
    let (fetched, said) = run(
        &world,
        &stub,
        Duration::from_secs(20),
        &AtomicBool::new(false),
        &|| Some(Interrupt::Int),
    );
    assert_eq!(fetched.err(), Some(ReadFailure::Interrupted));
    assert!(!world.taken.exists(), "the fetch never ran");
    assert!(said.is_empty(), "{said:?}");
}

#[test]
fn a_fetch_that_cannot_start_sweeps_nothing() {
    let world = world("fetch-spawn");
    std::fs::File::create(world.refs.join("chore.lock")).expect("a concurrent lock");
    let missing = world.bin.join("no-such-git").display().to_string();
    let (fetched, said) = run(
        &world,
        &missing,
        Duration::from_secs(20),
        &AtomicBool::new(false),
        &|| None,
    );
    assert!(matches!(fetched, Err(ReadFailure::Failed(_))));
    assert!(world.lock(), "a lock no fetch of ours took stays");
    assert!(said.is_empty(), "{said:?}");
}

fn ended(ended: Ended, group: GroupKill) -> Result<ProcessEnd, RunError> {
    Ok(ProcessEnd {
        ended,
        stdout: String::new(),
        stderr: String::new(),
        group,
        captured: Captured::Complete,
    })
}

#[test]
fn only_a_dead_group_that_did_not_exit_by_itself_is_swept() {
    let refused = || GroupKill::Refused {
        detail: "EPERM".into(),
    };
    let io = || std::io::Error::other("lost");
    assert_eq!(
        after(&ended(Ended::TimedOut, GroupKill::Killed), None),
        After::Sweep
    );
    assert_eq!(
        after(&ended(Ended::Cancelled, GroupKill::NothingLeft), None),
        After::Sweep
    );
    assert_eq!(
        after(&ended(Ended::Signalled, GroupKill::NothingLeft), None),
        After::Sweep
    );
    assert_eq!(
        after(
            &ended(Ended::Exited(1), GroupKill::NothingLeft),
            Some(Interrupt::Int)
        ),
        After::Sweep
    );
    assert_eq!(
        after(&ended(Ended::Exited(1), GroupKill::NothingLeft), None),
        After::Nothing
    );
    assert_eq!(
        after(
            &ended(Ended::Exited(0), GroupKill::NothingLeft),
            Some(Interrupt::Int)
        ),
        After::Nothing
    );
    assert!(matches!(
        after(&ended(Ended::TimedOut, refused()), None),
        After::Keep(why) if why.contains("EPERM")
    ));
    assert_eq!(
        after(&ended(Ended::Exited(1), refused()), None),
        After::Nothing
    );
    assert_eq!(after(&Err(RunError::Spawn(io())), None), After::Nothing);
    assert!(matches!(
        after(&Err(RunError::Wait(io())), None),
        After::Keep(_)
    ));
    assert!(matches!(
        after(&Err(RunError::ReaderPanicked("stdout")), None),
        After::Keep(_)
    ));
}

/// Both real runners clear the lock a real `git fetch` killed at its wall
/// left: the fetch hangs in its upload-pack, which sleeps.
#[test]
fn the_real_runners_fetch_through_the_sweep() {
    use super::super::{Real, RealProbes, Runner};
    let runners: [(&str, &dyn Runner); 2] = [("real", &Real), ("probes", &RealProbes)];
    for (tag, runner) in runners {
        let world = world(&format!("fetch-real-{tag}"));
        let origin = world.repo.parent().expect("scratch").join("origin.git");
        git(
            &world.repo,
            &["init", "-q", "--bare", &origin.display().to_string()],
        );
        git(
            &world.repo,
            &["remote", "add", "origin", &origin.display().to_string()],
        );
        git(
            &world.repo,
            &[
                "config",
                "remote.origin.uploadpack",
                "sleep 30; git-upload-pack",
            ],
        );
        // Stands for the lock the killed fetch took: fresh, under its ref.
        std::fs::File::create(world.refs.join("chore.lock")).expect("lock");
        let started = Instant::now();
        let fetched = runner.fetch(&["fetch", "origin"], &world.repo, Duration::from_secs(2));
        assert!(matches!(fetched, Err(ReadFailure::Failed(_))), "{tag}");
        assert!(started.elapsed() < Duration::from_secs(20), "{tag}");
        assert!(!world.lock(), "{tag}: the lock stays");
        assert!(world.old_lock(), "{tag}");
    }
}
