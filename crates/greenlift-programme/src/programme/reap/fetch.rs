//! A guarded `git fetch` that clears the ref locks a SIGKILL left.
//!
//! A guarded read gets SIGTERM first, so git removes its own locks (though a
//! SIGTERM or SIGINT during its ref writes can leave a 0-byte lock); but git
//! outlasting the 1 s grace, a second signal during the grace and the wall
//! each end it by SIGKILL, and git removes nothing then. Once the fetch's
//! process group is known dead, the ref locks modified since the fetch
//! started are removed ([`fetch_locks::clear`]), so the next fetch does not
//! fail with "cannot lock ref".

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use greenlift_core::procs::interrupt::{self, Interrupt};
use greenlift_core::procs::{run_read_with_timeout, Ended, GroupKill, ProcessEnd, RunError};

use super::{read_code, run_process, Cancel, Out, ReadFailure, PROBE_WALL};
use crate::programme::fetch_locks;
use crate::programme::say::{say, shown, shown_path};

/// A stderr line, said from the sweep's announcing thread too.
type Say<'a> = &'a (dyn Fn(String) + Sync);

/// One guarded fetch: what runs, and the signal state it reads.
struct Fetch<'a> {
    program: &'a str,
    args: &'a [&'a str],
    cwd: &'a Path,
    wall: Duration,
    /// The cancel of the read: raised by a deferred signal.
    cancel: &'a AtomicBool,
    /// The deferred signal, if one came; asked after the git directory is
    /// resolved and again once the fetch ended.
    pending: &'a dyn Fn() -> Option<Interrupt>,
    say: Say<'a>,
}

/// `git <args>` in `cwd` as a guarded read of the real process, with the
/// stopped fetch's ref locks cleared.
pub(super) fn fetch_process(args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, ReadFailure> {
    fetch_with(&Fetch {
        program: "git",
        args,
        cwd,
        wall,
        cancel: interrupt::flag(),
        pending: &interrupt::pending,
        say: &|line| say(format_args!("{line}")),
    })
}

/// What a fetch's end asks of its ref locks.
#[derive(Debug, PartialEq, Eq)]
enum After {
    /// Git ran to its own end, or never started: its locks are its own
    /// business.
    Nothing,
    /// Its group is dead and git may have had no chance to clean up.
    Sweep,
    /// Git may still run: nothing is removed, and the reason is said.
    Keep(String),
}

/// What the fetch's `end` asks for, with the signal `pending` after it.
fn after(end: &Result<ProcessEnd, RunError>, pending: Option<Interrupt>) -> After {
    let end = match end {
        Err(RunError::Spawn(_)) => return After::Nothing,
        Err(
            other @ (RunError::Wait(_) | RunError::ReaderPanicked(_) | RunError::PromptWrite(_)),
        ) => return After::Keep(other.to_string()),
        Ok(end) => end,
    };
    let stopped = match end.ended {
        Ended::Exited(0) => false,
        Ended::Exited(_) => pending.is_some(),
        Ended::Cancelled | Ended::TimedOut | Ended::Signalled => true,
    };
    match (&end.group, stopped) {
        (_, false) => After::Nothing,
        (GroupKill::Refused { detail }, true) => After::Keep(format!(
            "the fetch's process group could not be killed: {detail}"
        )),
        (GroupKill::NothingLeft | GroupKill::Killed, true) => After::Sweep,
    }
}

/// [`fetch_process`] for any program and signal state.
fn fetch_with(fetch: &Fetch<'_>) -> Result<Out, ReadFailure> {
    let git_dir = common_git_dir(fetch.cwd);
    // A signal that cancelled the `rev-parse`, or landed since, starts no
    // fetch.
    if (fetch.pending)().is_some() {
        return Err(ReadFailure::Interrupted);
    }
    let since = fetch_locks::since_now();
    // Held across the fetch and its sweep: the read's own guard is gone once
    // a second signal killed it, and a repeated signal must not end the
    // process before the sweep removed the locks.
    let reading = interrupt::reading();
    let mut command = std::process::Command::new(fetch.program);
    command.args(fetch.args).current_dir(fetch.cwd);
    let end = run_read_with_timeout(command, fetch.wall, fetch.cancel);
    let pending = (fetch.pending)();
    let head = format!("greenlift: {}: ", shown_path(fetch.cwd));
    let line = |text: String| (fetch.say)(format!("{head}{text}"));
    match after(&end, pending) {
        After::Nothing => drop(reading),
        After::Keep(why) => {
            drop(reading);
            line(format!(
                "ref locks not cleared: {} (git may still be running)",
                shown(&why)
            ));
            hint(&line);
        }
        After::Sweep => sweep(&git_dir, since, pending, reading, &line),
    }
    let end = end?;
    let code = read_code(end.ended, pending)?;
    Ok(Out {
        code,
        stdout: end.stdout,
        stderr: end.stderr,
    })
}

/// Clears the ref locks the stopped fetch left, then gives back the signal
/// guard `reading` and says what stays.
fn sweep(
    git_dir: &Result<PathBuf, String>,
    since: std::time::SystemTime,
    pending: Option<Interrupt>,
    reading: interrupt::Reading,
    line: &(dyn Fn(String) + Sync),
) {
    let git_dir = match git_dir {
        Ok(git_dir) => git_dir,
        Err(cause) => {
            drop(reading);
            line(format!(
                "could not look for ref locks the stopped fetch left: {}",
                shown(cause)
            ));
            hint(line);
            return;
        }
    };
    // A repeat waits only when a signal stopped the fetch (not its wall).
    let waits = if pending.is_some() {
        "; a repeated signal waits"
    } else {
        ""
    };
    let announce = format!("clearing the stopped fetch's ref locks{waits}");
    // Said from a thread the sweep does not wait for: a stderr that blocks
    // must not keep a repeated signal deferred. Joined once the guard is
    // gone, so the lines keep their order.
    let (removed, failures) = std::thread::scope(|scope| {
        let spawned = std::thread::Builder::new()
            .name("reap-lock-sweep".into())
            .spawn_scoped(scope, || line(announce.clone()));
        let cleared = fetch_locks::clear(git_dir, since);
        drop(reading);
        match spawned {
            Ok(handle) => drop(handle.join()), // a panic there: the panic hook reported it
            Err(_) => line(announce.clone()),
        }
        cleared
    });
    if removed > 0 {
        line(format!(
            "removed {removed} ref lock(s) the stopped fetch left"
        ));
    }
    for failure in &failures {
        line(format!("a ref lock may stay: {}", shown(failure)));
    }
    if !failures.is_empty() {
        hint(line);
    }
}

fn hint(line: &(dyn Fn(String) + Sync)) {
    line(
        "if the next fetch fails with \"cannot lock ref\", remove the .lock file \
         it names once no git runs there"
            .to_string(),
    );
}

/// The common git directory of the checkout at `dir`, where refs live for
/// every worktree.
fn common_git_dir(dir: &Path) -> Result<PathBuf, String> {
    let args = ["rev-parse", "--git-common-dir"];
    let out = run_process(("git", &args), dir, PROBE_WALL, Cancel::OnSignal, None)?;
    if out.code == 0 {
        Ok(dir.join(out.stdout.trim()))
    } else {
        Err(format!(
            "git rev-parse exit {}: {}",
            out.code,
            out.stderr.trim()
        ))
    }
}

#[cfg(test)]
mod tests;
