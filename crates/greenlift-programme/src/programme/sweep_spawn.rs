//! The hourly sweep (t42): the tick starts the hand sweep
//! (`~/.claude/skills/worktree-sweep/sweep.py --apply`) about once an hour,
//! and every 10 minutes while the disk is low.
//!
//! The tick claims the due time (the stamp) before it reaps and before it
//! spawns, so a missing script or a crashing sweep is retried at the next
//! due time, not every tick. The sweep starts detached, in its own session,
//! with its output appended to `<state>/orchestrator/sweep.log`. The pid file
//! holds the pid and the process start time, so a reused pid never counts as
//! alive.

use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_core::fsutil::write_atomic_with_mode;

use super::say::say;

/// How often a sweep is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cadence {
    Hourly,
    /// The disk is under its floor.
    DiskLow,
}

impl Cadence {
    fn secs(self) -> i64 {
        match self {
            Self::Hourly => 3600,
            Self::DiskLow => 600,
        }
    }
}

const PS_WALL: Duration = Duration::from_secs(10);

/// A tick-kept log is cut at this size: the whole file moves to `<name>.1`.
pub const LOG_LIMIT: u64 = 256 * 1024;

/// Moves `log` to `<log>.1` once it holds [`LOG_LIMIT`] bytes.
pub fn rotate_log(log: &Path) -> std::io::Result<()> {
    if !std::fs::metadata(log).is_ok_and(|meta| meta.len() >= LOG_LIMIT) {
        return Ok(());
    }
    let mut older = log.as_os_str().to_owned();
    older.push(".1");
    match std::fs::rename(log, older) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub fn stamp_path(state_dir: &Path) -> PathBuf {
    super::orchestrator::dir(state_dir).join("sweep.stamp")
}

pub fn pid_path(state_dir: &Path) -> PathBuf {
    super::orchestrator::dir(state_dir).join("sweep.pid")
}

pub fn log_path(state_dir: &Path) -> PathBuf {
    super::orchestrator::dir(state_dir).join("sweep.log")
}

/// The sweep script: `$GREENLIFT_SWEEP_SCRIPT`, else the skill's; `None` when
/// neither it nor `$HOME` is set.
pub fn script() -> Option<PathBuf> {
    match std::env::var_os("GREENLIFT_SWEEP_SCRIPT").filter(|path| !path.is_empty()) {
        Some(path) => Some(PathBuf::from(path)),
        None => std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(".claude/skills/worktree-sweep/sweep.py")),
    }
}

/// Pure: whether a sweep is due, given the stamp's unix time (if any).
pub fn due(now: i64, stamp: Option<i64>, cadence: Cadence) -> bool {
    stamp.is_none_or(|at| now - at >= cadence.secs())
}

/// The stamp's unix time; absent or unreadable is `None`.
pub fn read_stamp(state_dir: &Path) -> Option<i64> {
    stamp_at(&stamp_path(state_dir))
}

fn stamp_at(stamp: &Path) -> Option<i64> {
    std::fs::read_to_string(stamp).ok()?.trim().parse().ok()
}

/// When a sweep is due, records it (the stamp) and says so. The caller then
/// reaps and starts the sweep; a failed stamp write is a stderr line and
/// still counts as due, so a broken state directory is loud, not silent.
pub fn claim_due(state_dir: &Path, now: i64, cadence: Cadence) -> bool {
    if !due(now, read_stamp(state_dir), cadence) {
        return false;
    }
    write_stamp(state_dir, &stamp_path(state_dir), now);
    true
}

/// [`claim_due`] for a step of the tick with a stamp and a period of its own.
pub(crate) fn claim_every(state_dir: &Path, stamp: &Path, now: i64, every_secs: i64) -> bool {
    if stamp_at(stamp).is_some_and(|at| now - at < every_secs) {
        return false;
    }
    write_stamp(state_dir, stamp, now);
    true
}

fn write_stamp(state_dir: &Path, stamp: &Path, now: i64) {
    let written = super::orchestrator::ensure_dir(state_dir)
        .and_then(|_| write_atomic_with_mode(stamp, &now.to_string(), Some(0o600)));
    if let Err(cause) = written {
        say(format_args!(
            "greenlift: could not write {}: {cause}",
            stamp.display()
        ));
    }
}

/// What `ps` says about when a process started; `None` when it is gone or
/// `ps` did not answer in time.
fn start_of(pid: u32) -> Option<String> {
    let mut command = std::process::Command::new("ps");
    command
        .env("LC_ALL", "C")
        .args(["-o", "lstart=", "-p", &pid.to_string()]);
    let ended = greenlift_core::procs::run_with_timeout(command, PS_WALL, None, None).ok()?;
    let text = ended.stdout.trim().to_string();
    (ended.ended.succeeded() && !text.is_empty()).then_some(text)
}

/// Whether the sweep this tick started is still running: its pid is alive
/// with the start time recorded.
pub fn alive(state_dir: &Path) -> bool {
    lives(&pid_path(state_dir))
}

/// Whether the process `pid_file` records is still running.
pub(crate) fn lives(pid_file: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(pid_file) else {
        return false;
    };
    let Some((pid, start)) = text.trim().split_once(' ') else {
        return false;
    };
    pid.parse::<u32>()
        .ok()
        .and_then(start_of)
        .is_some_and(|started| started == start)
}

/// What the tick did about the sweep.
#[derive(Debug, PartialEq, Eq)]
pub enum Started {
    Running,
    Spawned(u32),
    /// The script or python is missing, or the spawn failed.
    Skipped(String),
}

/// Starts the sweep unless one runs. `python` is the interpreter, so a test
/// passes its own.
pub fn start(state_dir: &Path, script: &Path, python: &str) -> Started {
    if alive(state_dir) {
        return Started::Running;
    }
    if !script.is_file() {
        return Started::Skipped(format!(
            "the sweep script {} is missing; set GREENLIFT_SWEEP_SCRIPT",
            script.display()
        ));
    }
    if let Err(cause) = super::orchestrator::ensure_dir(state_dir) {
        return Started::Skipped(format!("orchestrator directory: {cause}"));
    }
    let mut command = std::process::Command::new(python);
    command
        .arg(script)
        .arg("--apply")
        .current_dir(std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from));
    match spawn_logged(command, &log_path(state_dir), &pid_path(state_dir)) {
        Ok(pid) => Started::Spawned(pid),
        Err(why) => Started::Skipped(why),
    }
}

/// Records `pid` with its start time in `pid_file`, for [`lives`].
pub(crate) fn record_pid(pid_file: &Path, pid: u32) {
    let name = pid_file.display();
    match start_of(pid) {
        Some(start) => {
            if let Err(cause) =
                write_atomic_with_mode(pid_file, &format!("{pid} {start}"), Some(0o600))
            {
                say(format_args!(
                    "greenlift: could not write {name}: {cause}; pid {pid} will not count as running"
                ));
            }
        }
        None => say(format_args!(
            "greenlift: could not read the start time of pid {pid}; {name} is not written"
        )),
    }
}

/// Starts `command` detached, in its own session, with its output appended
/// to `log` and its pid kept in `pid_file`.
pub(crate) fn spawn_logged(
    mut command: std::process::Command,
    log: &Path,
    pid_file: &Path,
) -> Result<u32, String> {
    let opened = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .and_then(|file| file.try_clone().map(|clone| (file, clone)));
    let (out, err) =
        opened.map_err(|cause| format!("could not open {}: {cause}", log.display()))?;
    command
        .stdin(std::process::Stdio::null())
        .stdout(out)
        .stderr(err);
    let program = command.get_program().to_string_lossy().into_owned();
    let child = greenlift_core::procs::own_session(command)
        .spawn()
        .map_err(|cause| format!("could not start {program}: {cause}"))?;
    let pid = child.id();
    record_pid(pid_file, pid);
    // The tick does not wait; it exits soon, and the child is reparented
    // when it ends (a longer-lived caller would leave a zombie until then).
    drop(child);
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("greenlift-sweep-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path); // a fresh scratch: absence is fine
        std::fs::create_dir_all(&path).expect("scratch");
        path
    }

    #[test]
    fn a_sweep_is_due_hourly_and_every_ten_minutes_when_low() {
        assert!(due(10_000, None, Cadence::Hourly));
        assert!(!due(10_000, Some(10_000 - 3599), Cadence::Hourly));
        assert!(due(10_000, Some(10_000 - 3600), Cadence::Hourly));
        assert!(!due(10_000, Some(10_000 - 599), Cadence::DiskLow));
        assert!(due(10_000, Some(10_000 - 600), Cadence::DiskLow));
    }

    #[test]
    fn claiming_a_due_sweep_stamps_it_even_when_the_script_is_missing() {
        let state = scratch("missing");
        assert!(claim_due(&state, 5_000, Cadence::Hourly));
        assert_eq!(read_stamp(&state), Some(5_000));
        assert!(!claim_due(&state, 5_100, Cadence::Hourly), "not due again");
        let started = start(&state, &state.join("none.py"), "python3");
        assert!(matches!(started, Started::Skipped(why) if why.contains("GREENLIFT_SWEEP_SCRIPT")));
    }

    // Unix only: the script runs under `sh`, and the start time that makes
    // the pid file alive is read with `ps`, which Windows does not have.
    #[cfg(unix)]
    #[test]
    fn the_spawn_logs_and_returns_before_the_script_ends() {
        let state = scratch("spawn");
        let script = state.join("fake.sh");
        std::fs::write(&script, "echo swept; sleep 3; echo late\n").expect("script");
        let began = std::time::Instant::now();
        let started = start(&state, &script, "sh");
        assert!(matches!(started, Started::Spawned(_)), "{started:?}");
        assert!(began.elapsed() < Duration::from_secs(2));
        assert!(alive(&state), "pid file with a matching start time");
        assert_eq!(start(&state, &script, "sh"), Started::Running);
        let log = log_path(&state);
        for _ in 0..40 {
            if std::fs::read_to_string(&log).is_ok_and(|text| text.contains("swept")) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the sweep wrote nothing to sweep.log");
    }
}
