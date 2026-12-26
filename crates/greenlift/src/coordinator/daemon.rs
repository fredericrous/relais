//! Starting and finding the daemon: the socket path, the lazy start, the
//! daemon log, the foreground entry and the effective limits.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::shared_state::{Principal, SharedState};
use greenlift_ledger::Ledger;
use greenlift_policy::policy::ConcurrencyLimits;

use super::client::Client;
use super::wire::CoordinatorError;
use super::Coordinator;

/// Defaults when machine settings name no limit. Illustrative sizing
/// (SPEC §23), not benchmark-derived.
pub const DEFAULT_LIMITS: ConcurrencyLimits = ConcurrencyLimits {
    max_active_agents: Some(6),
    max_active_agents_per_session: Some(3),
    // Unused: heavy commands default to a quarter of the cores (at least
    // one), which `effective_limits` computes on the machine it runs on.
    max_heavy_commands: None,
    max_training_jobs: Some(1),
    max_agent_depth: Some(3),
    max_agents_per_run: Some(24),
    training_when_idle: true,
};

const START_TIMEOUT: Duration = Duration::from_secs(5);
/// Where a daemon started on demand writes its stderr: each reap and
/// each sweep failure is one line there, so neither is lost to
/// /dev/null. Owner-only, beside the ledger; past `DAEMON_LOG_MAX` the
/// previous file is kept once as `coordinator.log.1`. A log that cannot
/// be opened costs the log, never the daemon.
fn daemon_log() -> std::process::Stdio {
    let Ok(dir) = greenlift_core::paths::state_dir() else {
        return std::process::Stdio::null();
    };
    let path = dir.join(DAEMON_LOG);
    if let Err(e) = greenlift_core::fsutil::rotate_if_over(&path, DAEMON_LOG_MAX) {
        eprintln!("greenlift coordinator: {} not rotated: {e}", path.display());
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match std::fs::create_dir_all(&dir).and_then(|()| options.open(&path)) {
        Ok(file) => file.into(),
        // Said on the starting CLI's stderr, the one place left to say it.
        Err(e) => {
            eprintln!(
                "greenlift coordinator: no daemon log at {}: {e}",
                path.display()
            );
            std::process::Stdio::null()
        }
    }
}

/// The daemon's log file, in the state directory.
pub const DAEMON_LOG: &str = "coordinator.log";
/// The size past which the daemon's log is rotated at the next start.
const DAEMON_LOG_MAX: u64 = 1024 * 1024;

/// The endpoint this user's coordinator serves on. Fallible for the same
/// reason the state directory is: without a home directory and without
/// `GREENLIFT_STATE_DIR` there is nowhere to put it (C10).
pub fn socket_path() -> Result<PathBuf, greenlift_core::paths::HomeUnset> {
    Ok(greenlift_core::paths::state_dir()?.join("greenlift.sock"))
}

/// Connect to the user's coordinator, starting one lazily when none
/// answers. Starting spawns `greenlift coordinator daemon` detached from
/// this CLI process so its exit cannot take the coordinator down.
pub fn ensure_running(socket_path: &Path) -> Result<Client, CoordinatorError> {
    // A path the OS cannot bind fails inside the detached daemon, whose
    // output goes nowhere, and would surface here only as a start timeout.
    if let Some(detail) = socket_path_too_long(socket_path) {
        return Err(CoordinatorError::Protocol {
            operation: "starting the coordinator",
            detail,
        });
    }
    let client = Client::new(socket_path.to_path_buf());
    match client.ping() {
        Ok(_) => return Ok(client),
        // A daemon is serving and speaks another protocol. Starting a
        // second one cannot help — it would lose the election to the
        // first — so say which it is instead of timing out (A2).
        Err(skew @ CoordinatorError::VersionSkew { .. }) => return Err(skew),
        Err(_) => {}
    }
    let exe = std::env::current_exe().map_err(|cause| CoordinatorError::Io {
        operation: "finding the greenlift executable",
        cause,
    })?;
    let mut command = std::process::Command::new(exe);
    command
        .args(["coordinator", "daemon"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(daemon_log());
    // Detached from this CLI's group (Unix) or console group (Windows),
    // so the CLI exiting cannot take the coordinator down.
    greenlift_core::procs::own_process_group(&mut command);
    command.spawn().map_err(|cause| CoordinatorError::Io {
        operation: "starting the coordinator",
        cause,
    })?;
    let started = Instant::now();
    while started.elapsed() < START_TIMEOUT {
        match client.ping() {
            Ok(_) => return Ok(client),
            Err(skew @ CoordinatorError::VersionSkew { .. }) => return Err(skew),
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(CoordinatorError::Protocol {
        operation: "starting the coordinator",
        detail: "it did not answer within the start timeout".into(),
    })
}

/// The longest Unix socket path the OS binds, in bytes: `sun_path` less its
/// terminating NUL (104 on macOS and the BSDs, 108 on Linux). `None` where
/// the coordinator listens on something else (Windows: loopback TCP).
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd"
))]
const MAX_SOCKET_PATH_BYTES: Option<usize> = Some(103);
#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd"
    ))
))]
const MAX_SOCKET_PATH_BYTES: Option<usize> = Some(107);
#[cfg(not(unix))]
const MAX_SOCKET_PATH_BYTES: Option<usize> = None;

/// Why `path` cannot be the coordinator's socket, if it is too long to bind.
fn socket_path_too_long(path: &Path) -> Option<String> {
    socket_path_over(path, MAX_SOCKET_PATH_BYTES?)
}

fn socket_path_over(path: &Path, max: usize) -> Option<String> {
    let len = path.as_os_str().len();
    (len > max).then(|| {
        format!(
            "the coordinator's socket path {} is {len} bytes, over the {max} this OS can bind; \
             point GREENLIFT_STATE_DIR at a shorter directory",
            path.display()
        )
    })
}

/// Foreground daemon entry used by `greenlift coordinator daemon`.
pub fn run_daemon(
    socket_path: &Path,
    limits: ConcurrencyLimits,
    ledger: Option<&Ledger>,
    agent_lease_ttl: Duration,
    disk_floor: u64,
    shared: Arc<dyn SharedState>,
    holder: Principal,
) -> Result<(), CoordinatorError> {
    let (coordinator, listener) =
        Coordinator::start(socket_path, limits, ledger, agent_lease_ttl, shared, holder)?;
    // The machine's `min_free_bytes` (SPEC §23): a heavy lease that asks
    // about the disk is held until its volumes stay above it.
    coordinator
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .set_disk(disk_floor, Arc::new(greenlift_core::disk::StatvfsProbe));
    coordinator.serve(listener)
}

/// Machine limits with the defaults filled in where nothing is set.
pub fn effective_limits(configured: &ConcurrencyLimits) -> ConcurrencyLimits {
    ConcurrencyLimits {
        max_active_agents: configured
            .max_active_agents
            .or(DEFAULT_LIMITS.max_active_agents),
        max_active_agents_per_session: configured
            .max_active_agents_per_session
            .or(DEFAULT_LIMITS.max_active_agents_per_session),
        max_heavy_commands: configured.max_heavy_commands.or(Some(
            greenlift_verify::verify::default_heavy_commands(
                greenlift_verify::verify::logical_cores(),
            ),
        )),
        max_training_jobs: configured
            .max_training_jobs
            .or(DEFAULT_LIMITS.max_training_jobs),
        max_agent_depth: configured
            .max_agent_depth
            .or(DEFAULT_LIMITS.max_agent_depth),
        max_agents_per_run: configured
            .max_agents_per_run
            .or(DEFAULT_LIMITS.max_agents_per_run),
        training_when_idle: configured.training_when_idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_limits_fill_defaults_only_where_unset() {
        let configured = ConcurrencyLimits {
            max_active_agents: Some(1),
            ..ConcurrencyLimits::default()
        };
        let effective = effective_limits(&configured);
        assert_eq!(effective.max_active_agents, Some(1));
        assert_eq!(effective.max_agents_per_run, Some(24));
        assert!(!effective.training_when_idle);
    }

    #[test]
    fn a_socket_path_over_the_os_limit_is_refused_with_the_remedy() {
        let short = Path::new("/tmp/rl/greenlift.sock");
        assert_eq!(socket_path_over(short, 103), None);
        let long = PathBuf::from(format!("/tmp/{}/greenlift.sock", "d".repeat(120)));
        let detail = socket_path_over(&long, 103).expect("too long");
        assert!(detail.contains("over the 103 this OS can bind"), "{detail}");
        assert!(detail.contains("GREENLIFT_STATE_DIR"), "{detail}");
        assert_eq!(socket_path_over(Path::new(&"a".repeat(103)), 103), None);
        assert!(socket_path_over(Path::new(&"a".repeat(104)), 103).is_some());
    }
}
