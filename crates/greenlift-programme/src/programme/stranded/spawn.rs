//! The tick's start of `greenlift programme stranded`: detached, at most every
//! ten minutes, never under the stop file or beside one that still runs. It
//! shares the stamp, the pid file and the log rotation with [`sweep_spawn`].

use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, SecondsFormat, Utc};

use crate::programme::say::say;
use crate::programme::{orchestrator, sweep_spawn};

/// The time between two starts.
pub const EVERY_SECS: i64 = 10 * 60;

/// The output of the passes the tick starts.
pub fn log_path(state_dir: &Path) -> PathBuf {
    orchestrator::dir(state_dir).join("stranded.log")
}

fn stamp_path(state_dir: &Path) -> PathBuf {
    orchestrator::dir(state_dir).join("stranded.stamp")
}

fn pid_path(state_dir: &Path) -> PathBuf {
    orchestrator::dir(state_dir).join("stranded.pid")
}

/// What one start is told.
pub struct Request<'a> {
    pub state_dir: &'a Path,
    /// This binary.
    pub exe: &'a Path,
    /// The tick's `--root`, handed on.
    pub root: Option<&'a Path>,
    pub now: DateTime<Utc>,
}

/// What the tick did about the pass.
#[derive(Debug, PartialEq, Eq)]
pub enum Started {
    /// The stop file stands.
    Stopped,
    Running,
    NotDue,
    Spawned(u32),
    Skipped(String),
}

/// Starts the pass when it is due. The stamp is written before the spawn, so
/// a start that fails is retried at the next due time, not every tick.
pub fn start(request: &Request<'_>) -> Started {
    let state_dir = request.state_dir;
    if orchestrator::stopped(state_dir).is_some() {
        return Started::Stopped;
    }
    if sweep_spawn::lives(&pid_path(state_dir)) {
        return Started::Running;
    }
    let stamp = stamp_path(state_dir);
    if !sweep_spawn::claim_every(state_dir, &stamp, request.now.timestamp(), EVERY_SECS) {
        return Started::NotDue;
    }
    let log = log_path(state_dir);
    if let Err(cause) = sweep_spawn::rotate_log(&log) {
        say(format_args!(
            "greenlift: could not rotate {}: {cause}",
            log.display()
        ));
    }
    if let Err(cause) = head(&log, request.now) {
        return Started::Skipped(format!("could not open {}: {cause}", log.display()));
    }
    let mut command = std::process::Command::new(request.exe);
    command.args(["programme", "stranded", "--from-tick", "--quiet"]);
    if let Some(root) = request.root {
        command.arg("--root").arg(root);
    }
    match sweep_spawn::spawn_logged(command, &log, &pid_path(state_dir)) {
        Ok(pid) => Started::Spawned(pid),
        Err(why) => Started::Skipped(why),
    }
}

/// The header of one pass's output.
fn head(log: &Path, now: DateTime<Utc>) -> std::io::Result<()> {
    let at = now.to_rfc3339_opts(SecondsFormat::Secs, true);
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?
        .write_all(format!("== {at} stranded\n").as_bytes())
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use chrono::DateTime;
    use greenlift_core::test_support::temp_dir;

    use super::{log_path, pid_path, start, Request, Started};
    use crate::programme::{orchestrator, sweep_spawn};

    #[test]
    fn a_start_is_due_every_ten_minutes_and_never_beside_one_or_under_the_stop() {
        let state = temp_dir("stranded-spawn");
        let first = DateTime::from_timestamp(1_000_000, 0).expect("time");
        let at = |secs: i64, exe: &str| {
            start(&Request {
                state_dir: &state,
                exe: Path::new(exe),
                root: None,
                now: first + chrono::Duration::seconds(secs),
            })
        };
        assert!(matches!(
            at(0, "/nonexistent/greenlift"),
            Started::Skipped(_)
        ));
        assert_eq!(
            at(599, "/bin/echo"),
            Started::NotDue,
            "claimed by the failure"
        );
        assert!(matches!(at(600, "/bin/echo"), Started::Spawned(_)));
        let log = log_path(&state);
        let wanted = "programme stranded --from-tick --quiet";
        let logged = (0..100).any(|_| {
            let found = std::fs::read_to_string(&log).is_ok_and(|text| text.contains(wanted));
            if !found {
                std::thread::sleep(Duration::from_millis(20));
            }
            found
        });
        assert!(logged, "the pass's output reaches the log");
        let text = std::fs::read_to_string(&log).expect("log");
        assert!(
            text.contains("== 1970-01-12T13:56:40Z stranded\n"),
            "{text}"
        );

        // This test's own process stands for a pass that still runs.
        sweep_spawn::record_pid(&pid_path(&state), std::process::id());
        assert_eq!(at(1200, "/bin/echo"), Started::Running);
        std::fs::remove_file(pid_path(&state)).expect("remove");
        std::fs::write(orchestrator::dir(&state).join("stop.json"), "stop").expect("stop");
        assert_eq!(at(1800, "/bin/echo"), Started::Stopped);
    }
}
