//! Helpers the in-file test modules share, and — because a crate above this
//! one and its integration suites build against this crate as an ordinary
//! dependency and cannot see `#[cfg(test)]` items — those suites too. The
//! module compiles under `cfg(test)` or the `testing` feature only, so a
//! normal build carries none of it; `SCRATCH_PREFIX`, which `doctor` reads in
//! production, lives in `paths`.
//!
//! It exists for one rule that was written out seventeen times and got
//! wrong in six of them. A test's scratch directory must be unique per
//! PROCESS and per CALL — the pid alone is shared by every test thread
//! in one binary, and a thread id is reused within it — and it must be
//! pre-cleaned, because a run of this suite that was killed leaves its
//! directories behind and the next run to draw that pid inherits them
//! (`tests.first-properties`). Written once, it is right once.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub use crate::paths::SCRATCH_PREFIX;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// The part of a fixture name that makes it this call's and no other's:
/// this process, and a monotonic counter within it.
pub fn unique_suffix() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// An empty directory named for `tag`, pre-cleaned and created, as a
/// value that removes it on drop — the same lifetime rule as
/// [`short_temp_dir`], for the same reason: a trailing `remove_dir_all`
/// does not run when a test panics, which is exactly when the artefacts
/// are least wanted and most likely.
///
/// Under `std::env::temp_dir()` rather than `/tmp`, so it is NOT where a
/// socket may live — on macOS that root is `/var/folders/...`, long
/// enough to spend most of a Unix socket path's 104-byte cap. It is also
/// a root `doctor`'s stray scan has to know about, since anything
/// stranded here is invisible under `/tmp`.
/// `pub` for the same reason `short_temp_dir` is: this module is test
/// scaffolding a test crate has to be able to see, so it is gated at the
/// module (`lib.rs`) rather than per item: `scripts/check-module-cycles.py`
/// allows one top-level `#[cfg(test)]` item per file, the trailing
/// `mod tests`, so that it knows where test code starts.
pub fn temp_dir(tag: &str) -> TempDir {
    TempDir(make(std::env::temp_dir(), tag))
}

/// The same, under the shortest root the platform has, as a value that
/// removes the directory when it drops — panic or not, so the lifetime
/// is this type's business rather than a trailing statement every call
/// site may or may not remember.
///
/// A Unix socket path is capped at 104 bytes on macOS and 108 on Linux,
/// and the per-user temp directory alone can spend most of that, so an
/// endpoint goes directly under `/tmp` — still in a directory of this
/// call's own, never at a fixed path two runs would share (A15). Where the
/// process's own temp dir is already short (a sandboxed worker's `TMPDIR`
/// is, and `/tmp` is not writable there) it is used instead.
pub fn short_temp_dir(tag: &str) -> TempDir {
    TempDir(make(short_root(std::env::temp_dir()), tag))
}

/// The longest temp dir, in bytes, that still leaves a socket path room.
const SHORT_ROOT_MAX: usize = 32;

/// The root for [`short_temp_dir`], given the process's temp dir: that dir
/// when it is short enough on unix, `/tmp` otherwise, the temp dir itself
/// elsewhere. Every arm is joined to `SCRATCH_PREFIX` by `make`, so none
/// can end up outside what doctor's scan counts.
fn short_root(candidate: PathBuf) -> PathBuf {
    if !cfg!(unix) || candidate.as_os_str().len() <= SHORT_ROOT_MAX {
        candidate
    } else {
        PathBuf::from("/tmp")
    }
}

/// A directory made by [`short_temp_dir`], removed on drop.
///
/// Cleanup is best effort: a leftover only costs disk, while a failure
/// here would hide the result the test actually produced.
pub struct TempDir(PathBuf);

impl std::ops::Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn make(root: PathBuf, tag: &str) -> PathBuf {
    let dir = root.join(format!("{SCRATCH_PREFIX}{tag}-{}", unique_suffix()));
    // Best effort: usually absent, and `create_dir_all` below reports
    // anything that keeps the directory from being made.
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).expect("a temp directory for the test");
    dir
}

/// Poll `ready` on a short interval until it holds or `patience` runs
/// out; `true` if it held.
///
/// The alternative — sleep long enough and hope — is the flake that
/// fails on a loaded CI runner and passes on the workstation, and it
/// pays the full sleep on every green run (`tests.first-properties`).
pub fn wait_until(patience: std::time::Duration, mut ready: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + patience;
    loop {
        if ready() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL);
    }
}

/// Run a script this test just wrote, once, with `prime`, its output
/// discarded and its exit code ignored. This takes macOS's assessment of
/// a fresh script's first exec off the clock of what is timed next. On Linux the
/// exec fails with "Text file busy" while another test's forked child
/// still holds the script's write handle, until that child execs; that
/// clears within milliseconds, so the exec is retried for up to 10 s.
#[cfg(unix)]
pub fn prime_script(script: &Path) {
    run_once_waiting_out_busy(script, "prime");
}

/// Write an executable `/bin/sh` script at `path` that runs `body`, then
/// [`prime_script`] it, so the caller's first exec is never refused with
/// "Text file busy". The script exits at once when its first argument is
/// `prime`, so `body` does not run while it is primed.
#[cfg(unix)]
pub fn shell_script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let text = format!("#!/bin/sh\n[ \"$1\" = prime ] && exit 0\n{body}\n");
    std::fs::write(path, text)
        .unwrap_or_else(|e| panic!("write the script {}: {e}", path.display()));
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("chmod {}: {e}", path.display()));
    prime_script(path);
}

/// Copy an executable (the binary under test, say) to `to`, then run the
/// copy once with `--version`, as [`prime_script`] does, so the caller's
/// first exec of it is never refused with "Text file busy". A sibling test
/// that forks while `fs::copy` holds the copy's write handle keeps that
/// handle until its child execs (CI run 52792837791).
#[cfg(unix)]
pub fn copy_executable(from: &Path, to: &Path) {
    std::fs::copy(from, to)
        .unwrap_or_else(|e| panic!("copy {} to {}: {e}", from.display(), to.display()));
    run_once_waiting_out_busy(to, "--version");
}

/// How long a primed run may take before it is killed and the test fails.
/// macOS checks a new executable on its first exec: 15–27 s measured under
/// load (`crates/greenlift/tests/it/fake_bin/mod.rs`), so the bound is that
/// file's `WARM_DEADLINE`, well past it.
#[cfg(unix)]
const RUN_DEADLINE: std::time::Duration = std::time::Duration::from_secs(300);

/// Run `path` once with `arg`, output discarded and exit code ignored,
/// retrying for up to 10 s while the exec fails with "Text file busy".
/// Once one exec succeeds, the write handle that made it busy is gone for
/// good: the file's own handle was closed before, and every fork that
/// inherited it has exec'd. The run itself is bounded by [`RUN_DEADLINE`]:
/// past it the child is killed, reaped and the test fails.
#[cfg(unix)]
fn run_once_waiting_out_busy(path: &Path, arg: &str) {
    let busy = |e: &std::io::Error| e.kind() == std::io::ErrorKind::ExecutableFileBusy;
    let mut last = None;
    let mut child = None;
    let spawned =
        wait_until(
            std::time::Duration::from_secs(10),
            || match std::process::Command::new(path)
                .arg(arg)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            {
                Ok(c) => {
                    child = Some(c);
                    true
                }
                Err(e) if busy(&e) => {
                    last = Some(e);
                    false
                }
                Err(e) => panic!("run {} {arg}: {e}", path.display()),
            },
        );
    assert!(
        spawned,
        "run {} {arg}: still busy: {last:?}",
        path.display()
    );
    let what = format!("run {} {arg}", path.display());
    wait_bounded(child.expect("spawned"), RUN_DEADLINE, &what);
}

/// Wait up to `patience` for `child` to exit; past that, kill it and fail
/// the test, naming `what` (`reliability.every-wait-is-bounded`).
#[cfg(unix)]
fn wait_bounded(
    mut child: std::process::Child,
    patience: std::time::Duration,
    what: &str,
) -> std::process::ExitStatus {
    let mut status = None;
    let exited = wait_until(patience, || match child.try_wait() {
        Ok(Some(s)) => {
            status = Some(s);
            true
        }
        Ok(None) => false,
        Err(e) => panic!("{what}: wait: {e}"),
    });
    if !exited {
        // The kill and the reap are reported, not checked: the test fails
        // here either way, and a child that exited meanwhile makes the kill
        // fail harmlessly.
        let killed = child.kill();
        let reaped = child.wait();
        panic!("{what}: still running after {patience:?}; kill: {killed:?}, reap: {reaped:?}");
    }
    status.expect("exited")
}

/// `true` if `holds` was still true at the end of `window`, sampled
/// throughout. For a property whose point is that nothing happens — a
/// process that must NOT die of the signal it was sent.
pub fn stays(window: std::time::Duration, mut holds: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + window;
    while std::time::Instant::now() < deadline {
        if !holds() {
            return false;
        }
        std::thread::sleep(POLL);
    }
    holds()
}

/// How often the two above look. Short enough that a ready test costs
/// the wait and nothing more.
const POLL: std::time::Duration = std::time::Duration::from_millis(10);

#[cfg(test)]
mod tests {
    use super::*;

    // The case a trailing `remove_dir_all(...).ok()` always missed: the
    // test body never reaches its last line. `Drop` runs during unwind
    // regardless.
    #[test]
    fn a_panicking_test_body_still_loses_its_directory() {
        let dir = short_temp_dir("panic-cleanup");
        let path = dir.to_path_buf();
        assert!(path.exists());
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _dir = dir;
            panic!("the test body never gets here on purpose");
        }));
        assert!(outcome.is_err());
        assert!(!path.exists());
    }

    // Unix only: off unix the temp dir is always the root.
    #[cfg(unix)]
    #[test]
    fn a_short_temp_dir_is_the_root_and_a_long_one_gives_way_to_tmp() {
        let short = PathBuf::from("/tmp/rl-0a1b2c3d");
        assert_eq!(short_root(short.clone()), short);
        let long = PathBuf::from("/var/folders/zz/0123456789abcdefghijklmnopqrstuv/T");
        assert!(long.as_os_str().len() > SHORT_ROOT_MAX);
        assert_eq!(short_root(long), PathBuf::from("/tmp"));
    }

    // The race of CI run 52792837791, held open on purpose: a write handle
    // on the copy's destination that outlives the copy (a sibling test's
    // forked child holds it until it execs). Opened here, before the copy,
    // and dropped 200 ms after the copy has landed, so a `copy_executable`
    // that only copied would meet it on the plain exec below, which runs
    // before the closer is joined.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_copy_still_open_for_writing_elsewhere_runs_once_the_handle_closes() {
        let dir = short_temp_dir("busy-copy");
        let copy = dir.join("true");
        let source = Path::new("/bin/true");
        let size = std::fs::metadata(source).unwrap().len();
        let handle = std::fs::File::create(&copy).unwrap();
        let landed = copy.clone();
        let closer = std::thread::spawn(move || {
            let copied = wait_until(std::time::Duration::from_secs(10), || {
                std::fs::metadata(&landed).is_ok_and(|m| m.len() == size)
            });
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(handle);
            copied
        });
        copy_executable(source, &copy);
        let ran = std::process::Command::new(&copy).spawn();
        assert!(closer.join().unwrap(), "the copy never landed");
        let status = wait_bounded(ran.unwrap(), RUN_DEADLINE, "run the copy");
        assert!(status.success());
    }

    // The same race on a script: the handle is opened before the call and
    // dropped 200 ms after the script has landed, so a `shell_script` that
    // only wrote would meet it on the plain exec below.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_script_still_open_for_writing_elsewhere_runs_once_the_handle_closes() {
        let dir = short_temp_dir("busy-script");
        let script = dir.join("script");
        let handle = std::fs::File::create(&script).unwrap();
        let landed = script.clone();
        let closer = std::thread::spawn(move || {
            let written = wait_until(std::time::Duration::from_secs(10), || {
                std::fs::read_to_string(&landed).is_ok_and(|text| text.ends_with(": landed\n"))
            });
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(handle);
            written
        });
        shell_script(&script, ": landed");
        let ran = std::process::Command::new(&script).spawn();
        assert!(closer.join().unwrap(), "the script never landed");
        let status = wait_bounded(ran.unwrap(), RUN_DEADLINE, "run the script");
        assert!(status.success());
    }

    #[cfg(unix)]
    #[test]
    fn a_script_body_does_not_run_while_it_is_primed() {
        let dir = short_temp_dir("primed-script");
        let marker = dir.join("ran");
        shell_script(&dir.join("script"), &format!(": > '{}'", marker.display()));
        assert!(!marker.exists());
    }

    // The bound of `wait_bounded` holds: a child still running at its
    // patience is killed and reaped, and the test fails naming it.
    #[cfg(unix)]
    #[test]
    fn a_run_past_its_patience_is_killed_and_fails() {
        let child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        let outcome = std::panic::catch_unwind(|| {
            wait_bounded(child, std::time::Duration::from_millis(50), "run sleep")
        });
        let message = *outcome.unwrap_err().downcast::<String>().unwrap();
        assert!(
            message.starts_with("run sleep: still running after"),
            "{message}"
        );
        assert!(message.contains("kill: Ok(())"), "{message}");
        let probe = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let alive = wait_bounded(probe, RUN_DEADLINE, "kill -0");
        assert!(!alive.success(), "sleep {pid} still alive");
    }
}
