//! Atomic election: the OS lock that makes one coordinator per user, and
//! the stale-socket probe before binding the endpoint.

use std::path::Path;

use crate::ipc::{Listener, Stream};
use greenlift_core::procs::LockFile;

use super::wire::CoordinatorError;

/// Atomic election (SPEC §23): an OS lock on `coordinator.lock`, held
/// for the winner's lifetime. Simultaneous startups never create
/// independent schedulers, and a coordinator that dies — cleanly, by
/// panic, or by SIGKILL — releases the lock at the kernel, so the next
/// `greenlift run` elects without anybody deleting a file.
///
/// The PID inside the file is informational. It used to be the election
/// itself (`create_new` plus a liveness check on the content), and after
/// a SIGKILL that PID got recycled by some unrelated process: every
/// later election read a live PID, concluded a coordinator was serving,
/// and refused — for ever (C7). The kernel does not confuse a recycled
/// PID for a lock holder.
///
/// Returns the listener and the lock, which the winner must keep.
pub fn elect(socket_path: &Path) -> Result<(Listener, LockFile), CoordinatorError> {
    // `--socket /` is the only path with no directory to hold it: a
    // refusal, not a panic, because the path is operator input.
    let state_dir = socket_path
        .parent()
        .ok_or_else(|| CoordinatorError::Connect {
            socket: socket_path.to_path_buf(),
            cause: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "the socket path names no directory to hold the coordinator's state",
            ),
        })?;
    std::fs::create_dir_all(state_dir).map_err(|cause| CoordinatorError::Connect {
        socket: socket_path.to_path_buf(),
        cause,
    })?;
    // The endpoint's directory is the second half of the permission
    // restriction SPEC §23 asks for: a 0600 socket inside a
    // world-readable directory is still a name everybody can see and a
    // path somebody else could replace. Owner-only, verified.
    crate::ipc::restrict_directory(state_dir).map_err(|cause| CoordinatorError::Io {
        operation: "restricting the coordinator state directory",
        cause,
    })?;
    let lock_path = state_dir.join("coordinator.lock");
    let mut lock = match LockFile::try_acquire(&lock_path) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            return Err(CoordinatorError::Election {
                detail: "another coordinator is already serving this user".into(),
            })
        }
        Err(e) => {
            return Err(CoordinatorError::Election {
                detail: format!("cannot take the lock at {}: {e}", lock_path.display()),
            })
        }
    };
    // Who holds it, for a human reading the state directory. A failure
    // here is not an election failure: the lock is already ours, and the
    // file's content was never the election's evidence (C7).
    let _ = lock.write_pid();
    finish_election(socket_path).map(|listener| (listener, lock))
}

fn finish_election(socket_path: &Path) -> Result<Listener, CoordinatorError> {
    if socket_path.exists() {
        // A leftover endpoint from a crashed coordinator: prove it is dead
        // by attempting a connect before removing it.
        if Stream::connect(socket_path).is_ok() {
            return Err(CoordinatorError::Election {
                detail: "a live coordinator answered on the socket; not taking over".into(),
            });
        }
        std::fs::remove_file(socket_path).map_err(|cause| CoordinatorError::Connect {
            socket: socket_path.to_path_buf(),
            cause,
        })?;
    }
    // Permission-restricted (SPEC §23): the endpoint binds owner-only.
    Listener::bind(socket_path).map_err(|cause| CoordinatorError::Connect {
        socket: socket_path.to_path_buf(),
        cause,
    })
}
