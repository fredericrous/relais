//! What [`GhMainCi`] remembers and reads at once, against a `/bin/sh` shim
//! in place of `gh`.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::main_ci::{CacheWrites, Verdict};

use super::{GhMainCi, MainCi};

const NO_RUNS: &str = r#"echo '{"workflow_runs":[]}'"#;

fn scratch(name: &str) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("greenlift-main-ci-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path); // a fresh scratch: absence is fine
    std::fs::create_dir_all(&path).expect("scratch");
    path
}

/// A `gh` that appends the path it is asked for to `<dir>/log`, then runs
/// `script`.
fn shim(dir: &Path, script: &str) -> PathBuf {
    let path = dir.join("gh");
    let log = dir.join("log");
    let text = format!("#!/bin/sh\necho \"$2\" >> '{}'\n{script}\n", log.display());
    std::fs::write(&path, text).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn asked(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("log")).map_or(0, |log| log.lines().count())
}

/// A checkout at `<dir>/<checkout>` whose origin is `o/<name>` on GitHub.
fn checkout(dir: &Path, checkout: &str, name: &str) -> PathBuf {
    let path = dir.join(checkout);
    std::fs::create_dir_all(&path).unwrap();
    let url = format!("git@github.com:o/{name}.git");
    for args in [&["init", "-q"][..], &["remote", "add", "origin", &url]] {
        let status = Command::new("git")
            .arg("-C")
            .arg(&path)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    }
    path
}

fn reader(dir: &Path, program: PathBuf, interrupted: fn() -> bool) -> GhMainCi {
    let mut ci = GhMainCi::in_state(dir, interrupted);
    ci.source.program = program;
    ci
}

fn no_completed_run() -> Verdict {
    Verdict::Unknown("no completed run on main".to_string())
}

#[test]
fn a_verdict_is_asked_once_and_remembered_when_nothing_is_written() {
    let dir = scratch("remembered");
    let repo = checkout(&dir, "r", "r");
    let ci = reader(&dir, shim(&dir, NO_RUNS), || false);
    let gate = Gate::new(1);
    for _ in 0..2 {
        let verdict = ci.verdict(&gate, &repo, CacheWrites::ReadOnly);
        assert_eq!(verdict, no_completed_run());
    }
    assert_eq!(asked(&dir), 1);
    assert!(!dir.join("orchestrator").exists());
}

/// Present while the signal of the interrupted read is pending.
static SIGNAL: OnceLock<PathBuf> = OnceLock::new();

#[test]
fn an_interrupted_read_is_neither_remembered_nor_written() {
    let dir = scratch("cut");
    let repo = checkout(&dir, "r", "r");
    let signal = SIGNAL.get_or_init(|| dir.join("signal"));
    // The signal arrives while the child runs.
    let script = format!("touch '{}'\nexec sleep 5", signal.display());
    let ci = reader(&dir, shim(&dir, &script), || {
        SIGNAL.get().is_some_and(|signal| signal.exists())
    });
    let cache = dir.join("orchestrator/main-ci");
    std::fs::create_dir_all(&cache).unwrap();
    let file = cache.join("o__r.json");
    let stale = r#"{"read_at_secs":1,"verdict":{"state":"green"}}"#;
    std::fs::write(&file, stale).unwrap();
    let gate = Gate::new(1);

    let cut = ci.verdict(&gate, &repo, CacheWrites::Write);
    assert!(
        matches!(&cut, Verdict::Unknown(reason) if reason.contains("interrupted")),
        "{cut:?}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), stale);

    std::fs::remove_file(signal).unwrap();
    shim(&dir, NO_RUNS);
    let again = ci.verdict(&gate, &repo, CacheWrites::Write);
    assert_eq!(again, no_completed_run());
    assert_eq!(asked(&dir), 2);
}

#[test]
fn a_file_hit_expires_at_the_files_own_time() {
    let dir = scratch("expiry");
    let repo = checkout(&dir, "r", "r");
    let now = Arc::new(AtomicU64::new(1_200));
    let mut ci = reader(&dir, shim(&dir, NO_RUNS), || false);
    let clock = Arc::clone(&now);
    ci.clock = Box::new(move || {
        SystemTime::UNIX_EPOCH + Duration::from_secs(clock.load(Ordering::Relaxed))
    });
    let cache = dir.join("orchestrator/main-ci");
    std::fs::create_dir_all(&cache).unwrap();
    let file = cache.join("o__r.json");
    std::fs::write(
        &file,
        r#"{"read_at_secs":1000,"verdict":{"state":"green"}}"#,
    )
    .unwrap();
    let gate = Gate::new(1);
    let ask = || ci.verdict(&gate, &repo, CacheWrites::ReadOnly);

    assert_eq!(ask(), Verdict::Green);
    // Without the file, only memory can answer green.
    std::fs::remove_file(&file).unwrap();
    now.store(1_299, Ordering::Relaxed);
    assert_eq!(ask(), Verdict::Green);
    assert_eq!(asked(&dir), 0);
    now.store(1_300, Ordering::Relaxed);
    assert_eq!(ask(), no_completed_run());
    assert_eq!(asked(&dir), 1);
}

#[test]
fn two_repositories_are_read_at_once_and_each_once() {
    let dir = scratch("together");
    let dirs = [
        checkout(&dir, "a", "a"),
        checkout(&dir, "a-again", "a"),
        checkout(&dir, "b", "b"),
    ];
    // Each child answers only once both have started; alone it gives up.
    let script = format!(
        "cd '{}' || exit 1\ncase \"$2\" in repos/o/a/*) me=a other=b ;; *) me=b other=a ;; esac\n\
         touch \"in-$me\"\ntries=0\nwhile [ ! -e \"in-$other\" ]; do\n\
         tries=$((tries + 1)); [ $tries -gt 500 ] && exit 1; sleep 0.01\ndone\n{NO_RUNS}",
        dir.display()
    );
    let ci = reader(&dir, shim(&dir, &script), || false);
    let gate = Gate::new(4);

    ci.read_ahead(&gate, &dirs, CacheWrites::ReadOnly);
    assert_eq!(asked(&dir), 2);
    for repo in &dirs {
        let verdict = ci.verdict(&gate, repo, CacheWrites::ReadOnly);
        assert_eq!(verdict, no_completed_run());
    }
    assert_eq!(asked(&dir), 2);
}

#[test]
fn a_directorys_name_is_asked_once_and_an_error_again() {
    let dir = scratch("named");
    let repo = checkout(&dir, "r", "r");
    let ci = reader(&dir, shim(&dir, NO_RUNS), || false);
    let gate = Gate::new(1);
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    };

    // No origin: an error, so the next ask starts git again and finds one.
    git(&["remote", "remove", "origin"]);
    assert_eq!(ci.repo_key(&gate, &repo).unwrap(), "r");
    git(&["remote", "add", "origin", "git@github.com:o/first.git"]);
    let named = ci.repo_key(&gate, &repo).unwrap();
    assert_eq!(named, "o__first");

    // A git started now would read the other remote.
    git(&["remote", "set-url", "origin", "git@github.com:o/second.git"]);
    assert_eq!(ci.repo_key(&gate, &repo).unwrap(), named);
    let verdict = ci.verdict(&gate, &repo, CacheWrites::ReadOnly);
    assert_eq!(verdict, no_completed_run());
    let log = std::fs::read_to_string(dir.join("log")).unwrap();
    assert!(log.starts_with("repos/o/first/"), "{log}");
}
