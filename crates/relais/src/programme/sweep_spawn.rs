//! The hourly sweep (t42): the tick starts the hand sweep
//! (`~/.claude/skills/worktree-sweep/sweep.py --apply`) about once an hour,
//! and every 10 minutes while the disk is low.
//!
//! The sweep starts detached, in its own session, with its output appended to
//! `<state>/orchestrator/sweep.log`. The stamp is written before the spawn, so
//! a sweep that crashes is retried at the next due time. The pid file holds
//! the pid and the process start time, so a reused pid never counts as alive.

use std::path::{Path, PathBuf};

use greenlift_core::fsutil::write_atomic_with_mode;

/// Seconds between sweeps.
pub const EVERY_SECS: i64 = 3600;
/// Seconds between sweeps while the disk is under its floor.
pub const EVERY_SECS_LOW: i64 = 600;

pub fn stamp_path(state_dir: &Path) -> PathBuf {
    super::orchestrator::dir(state_dir).join("sweep.stamp")
}

pub fn pid_path(state_dir: &Path) -> PathBuf {
    super::orchestrator::dir(state_dir).join("sweep.pid")
}

pub fn log_path(state_dir: &Path) -> PathBuf {
    super::orchestrator::dir(state_dir).join("sweep.log")
}

/// The sweep script: `$RELAIS_SWEEP_SCRIPT`, else the skill's.
pub fn script() -> PathBuf {
    match std::env::var_os("RELAIS_SWEEP_SCRIPT").filter(|v| !v.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".claude/skills/worktree-sweep/sweep.py"),
    }
}

/// Pure: whether a sweep is due, given the stamp's unix time (if any).
pub fn due(now: i64, stamp: Option<i64>, low: bool) -> bool {
    let every = if low { EVERY_SECS_LOW } else { EVERY_SECS };
    stamp.is_none_or(|at| now - at >= every)
}

/// The stamp's unix time; absent or unreadable is `None`.
pub fn read_stamp(state_dir: &Path) -> Option<i64> {
    std::fs::read_to_string(stamp_path(state_dir))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// What `ps` says about when a process started; `None` when it is gone.
fn start_of(pid: u32) -> Option<String> {
    let out = std::process::Command::new("ps")
        .env("LC_ALL", "C")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// Whether the sweep this tick started is still running: its pid is alive
/// with the start time recorded.
pub fn alive(state_dir: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(pid_path(state_dir)) else {
        return false;
    };
    let Some((pid, start)) = text.trim().split_once(' ') else {
        return false;
    };
    pid.parse::<u32>()
        .ok()
        .and_then(start_of)
        .is_some_and(|now| now == start)
}

/// What the tick did about the sweep.
#[derive(Debug, PartialEq, Eq)]
pub enum Started {
    NotDue,
    Running,
    Spawned(u32),
    /// The script or python is missing, or the spawn failed.
    Skipped(String),
}

/// Starts the sweep when it is due and none runs. `command` is the program
/// and leading arguments (`python3`), so a test passes its own.
pub fn maybe_start(state_dir: &Path, now: i64, low: bool, script: &Path, python: &str) -> Started {
    if !due(now, read_stamp(state_dir), low) {
        return Started::NotDue;
    }
    if alive(state_dir) {
        return Started::Running;
    }
    if !script.is_file() {
        return Started::Skipped(format!(
            "the sweep script {} is missing; set RELAIS_SWEEP_SCRIPT",
            script.display()
        ));
    }
    if let Err(error) = super::orchestrator::ensure_dir(state_dir) {
        return Started::Skipped(format!("orchestrator directory: {error}"));
    }
    // The stamp first: a crashing sweep is retried at the next due time.
    if let Err(error) =
        write_atomic_with_mode(&stamp_path(state_dir), &now.to_string(), Some(0o600))
    {
        return Started::Skipped(format!("could not write sweep.stamp: {error}"));
    }
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path(state_dir));
    let (out, err) = match log.and_then(|file| file.try_clone().map(|clone| (file, clone))) {
        Ok(pair) => pair,
        Err(error) => return Started::Skipped(format!("could not open sweep.log: {error}")),
    };
    let mut command = std::process::Command::new(python);
    command
        .arg(script)
        .arg("--apply")
        .current_dir(std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from))
        .stdin(std::process::Stdio::null())
        .stdout(out)
        .stderr(err);
    let mut command = greenlift_core::procs::own_session(command);
    match command.spawn() {
        Ok(child) => {
            let pid = child.id();
            if let Some(start) = start_of(pid) {
                let _ = write_atomic_with_mode(
                    &pid_path(state_dir),
                    &format!("{pid} {start}"),
                    Some(0o600),
                );
            }
            // The tick does not wait; the child is reparented when it exits.
            drop(child);
            Started::Spawned(pid)
        }
        Err(error) => Started::Skipped(format!("could not start {python}: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("relais-sweep-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("scratch");
        path
    }

    #[test]
    fn a_sweep_is_due_hourly_and_every_ten_minutes_when_low() {
        assert!(due(10_000, None, false));
        assert!(!due(10_000, Some(10_000 - 3599), false));
        assert!(due(10_000, Some(10_000 - 3600), false));
        assert!(!due(10_000, Some(10_000 - 599), true));
        assert!(due(10_000, Some(10_000 - 600), true));
    }

    #[test]
    fn a_missing_script_is_a_skip_and_no_stamp() {
        let state = scratch("missing");
        let started = maybe_start(&state, 5_000, false, &state.join("none.py"), "python3");
        assert!(matches!(started, Started::Skipped(why) if why.contains("RELAIS_SWEEP_SCRIPT")));
        assert_eq!(read_stamp(&state), None);
    }

    #[test]
    fn the_spawn_stamps_logs_and_returns_before_the_script_ends() {
        let state = scratch("spawn");
        let script = state.join("fake.sh");
        std::fs::write(&script, "echo swept; sleep 3; echo late\n").expect("script");
        let began = std::time::Instant::now();
        let started = maybe_start(&state, 5_000, false, &script, "sh");
        assert!(matches!(started, Started::Spawned(_)), "{started:?}");
        assert!(began.elapsed() < std::time::Duration::from_secs(2));
        assert_eq!(read_stamp(&state), Some(5_000));
        assert!(alive(&state), "pid file with a matching start time");
        // Not due again, and not while alive even when due.
        assert_eq!(
            maybe_start(&state, 5_100, false, &script, "sh"),
            Started::NotDue
        );
        assert_eq!(
            maybe_start(&state, 9_000, false, &script, "sh"),
            Started::Running
        );
        let log = log_path(&state);
        for _ in 0..40 {
            if std::fs::read_to_string(&log).is_ok_and(|text| text.contains("swept")) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("the sweep wrote nothing to sweep.log");
    }
}
