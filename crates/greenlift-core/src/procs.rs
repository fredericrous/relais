//! Process facts and signals, one vocabulary on every platform.
//!
//! The coordinator asks "is this PID alive" without sending anything
//! that could terminate it, tells a cancelled worker to stop, names the
//! parent process a CLI call belongs to, and the adapter kills a whole
//! worker tree on timeout or cancellation. Unix spells these `kill(2)`,
//! `getppid(2)` and process groups; Windows spells them process handles
//! and a Toolhelp snapshot. Nothing above this module spells them at all.

use std::convert::Infallible;
use std::io;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod session_kill;

mod session;
pub use session::{
    is_uuid, pgrep_argv, probe_argv, read_registry, registry_dir, Argv, HostEntry, Registry,
    RegistryAnswer, PGREP_BUDGET,
};

/// The host's 5-minute load average (`getloadavg(3)` index 1), or `None`
/// when it cannot be read: fewer than two samples, or a value that is not
/// finite or is negative. Unix only; elsewhere there is no such figure.
#[cfg(unix)]
pub fn load_average_5m() -> Option<f64> {
    let mut samples = [0.0_f64; 3];
    // SAFETY: `samples` holds three f64, the count passed.
    let read = unsafe { libc::getloadavg(samples.as_mut_ptr(), 3) };
    sample_5m(&samples, read)
}

#[cfg(not(unix))]
pub fn load_average_5m() -> Option<f64> {
    None
}

/// The 5-minute sample of a `getloadavg` answer of `read` samples.
pub fn sample_5m(samples: &[f64; 3], read: i32) -> Option<f64> {
    let load = samples[1];
    (read >= 2 && load.is_finite() && load >= 0.0).then_some(load)
}

/// Is there a live process with this PID? Never a signal that could
/// terminate anything (SPEC §23: lease expiry does not prove death).
///
/// "Alive" means a process with this PID exists, not that it is the
/// process the caller bound. A PID the OS reused between the bind and
/// the question reads as alive, and nothing portable distinguishes it:
/// the process start time that would is `/proc` on Linux, `sysctl` on
/// macOS and a `GetProcessTimes` handle on Windows — three bindings and
/// no shared vocabulary. So the coordinator checks liveness AT BIND
/// (`AdmissionState::bind`), keeps the binding time, and treats reuse
/// within a lease's lifetime as undetected: the documented limit of C6.
pub fn alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    imp::alive(pid)
}

/// When a process started, as an opaque token that is stable for the life
/// of that process and differs for a later process that reuses its pid.
/// `None` when it cannot be read (the process is gone, another pid
/// namespace hides it, or the platform has no reader): the caller then
/// has no evidence either way and must not invent one.
pub fn start_time(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    imp::start_time(pid)
}

/// Which request was being delivered, for the error that says it was
/// not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalKind {
    Terminate,
    Kill,
}

impl SignalKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Terminate => "terminate",
            Self::Kill => "kill",
        }
    }
}

/// Why the OS would not deliver a signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalFailure {
    /// No process has that PID any more: it is already over. Nothing
    /// was delivered and nothing needs to be.
    Gone,
    /// A process with that PID exists and does not belong to this user
    /// (`EPERM`, `ERROR_ACCESS_DENIED`). Since greenlift only ever binds
    /// PIDs of processes it launched, that means the number was
    /// recycled: the worker is gone and a stranger has its PID.
    /// Escalating would mean signalling the stranger.
    NotOurs,
    /// Anything else the OS reported. It may pass.
    Refused,
}

/// A signal the OS would not take, naming what was being sent to whom.
#[derive(Debug)]
pub struct SignalError {
    pub pid: u32,
    pub signal: SignalKind,
    pub cause: SignalFailure,
    source: io::Error,
}

impl SignalError {
    /// The OS's refusal to deliver `signal` to `pid`, its cause classified.
    pub fn new(pid: u32, signal: SignalKind, source: io::Error) -> Self {
        Self {
            pid,
            signal,
            cause: imp::classify(pid, &source),
            source,
        }
    }

    /// Could this delivery succeed if it were tried again? A process
    /// that is gone, or one that is not ours, never will — there is
    /// nothing left to deliver to in either case, and retrying `NotOurs`
    /// means signalling a stranger every reconcile for ever.
    pub fn could_pass(&self) -> bool {
        match self.cause {
            SignalFailure::Gone | SignalFailure::NotOurs => false,
            SignalFailure::Refused => true,
        }
    }
}

impl std::fmt::Display for SignalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.cause {
            SignalFailure::Gone => "no such process".to_string(),
            SignalFailure::NotOurs => {
                "the process with that pid is not ours, so the pid was recycled".to_string()
            }
            SignalFailure::Refused => self.source.to_string(),
        };
        write!(
            f,
            "{} could not be delivered to pid {}: {what}",
            self.signal.as_str(),
            self.pid
        )
    }
}

impl std::error::Error for SignalError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Ask a worker to stop: SIGTERM on Unix, `TerminateProcess` on Windows,
/// which has no gentler cross-process request.
///
/// The result is the delivery, not the worker's answer. Discarding it
/// let the coordinator record a cancellation it had never sent, and read
/// `EPERM` on a recycled PID as a worker that had been asked politely
/// and would be killed next (A7).
pub fn terminate(pid: u32) -> Result<(), SignalError> {
    deliver(pid, SignalKind::Terminate)
}

/// Stop a worker that ignored `terminate`: SIGKILL on Unix, the same
/// `TerminateProcess` on Windows, which is already unblockable. The
/// coordinator escalates to this exactly once per cancelled dispatch,
/// one grace period after the polite request (SPEC §23 cancellation).
pub fn kill(pid: u32) -> Result<(), SignalError> {
    deliver(pid, SignalKind::Kill)
}

fn deliver(pid: u32, signal: SignalKind) -> Result<(), SignalError> {
    if pid == 0 {
        // PID 0 is "this process group" on Unix and no process at all
        // here: a dispatch with nothing bound, never a target.
        return Err(SignalError {
            pid,
            signal,
            cause: SignalFailure::Gone,
            source: io::Error::from(io::ErrorKind::NotFound),
        });
    }
    imp::signal(pid, signal).map_err(|source| SignalError::new(pid, signal, source))
}

/// The monotonic clock that counts sleep: `CLOCK_MONOTONIC` on darwin (it
/// is `mach_continuous_time` there) and `CLOCK_BOOTTIME` on Linux. `None`
/// elsewhere or when the read fails, where no suspend is detected.
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "linux",
    target_os = "android"
))]
pub fn sleep_counting_millis() -> Option<i64> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const SLEEP_COUNTING: libc::clockid_t = libc::CLOCK_MONOTONIC;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const SLEEP_COUNTING: libc::clockid_t = libc::CLOCK_BOOTTIME;

    let mut reading = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `reading` is a valid, writable `timespec` for the whole call,
    // and `clock_gettime` writes only through that pointer.
    let status = unsafe { libc::clock_gettime(SLEEP_COUNTING, &mut reading) };
    if status != 0 {
        return None;
    }
    let since_origin = std::time::Duration::new(
        u64::try_from(reading.tv_sec).ok()?,
        u32::try_from(reading.tv_nsec).ok()?,
    );
    i64::try_from(since_origin.as_millis()).ok()
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "linux",
    target_os = "android"
)))]
pub fn sleep_counting_millis() -> Option<i64> {
    None
}

/// This machine's host name, for naming the node that holds shared seats
/// (an-t17); `None` when the OS gives none or an empty one.
#[cfg(unix)]
pub fn host_name() -> Option<String> {
    let mut buffer = [0u8; 256];
    // SAFETY: the buffer is valid for its whole length, and `gethostname`
    // writes at most that many bytes.
    let rc = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) };
    if rc != 0 {
        return None;
    }
    let end = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
    let name = String::from_utf8_lossy(&buffer[..end]).trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// This machine's host name: Windows states it in `COMPUTERNAME`.
#[cfg(windows)]
pub fn host_name() -> Option<String> {
    std::env::var("COMPUTERNAME")
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// The uid this process runs as: who the coordinator serves.
#[cfg(unix)]
pub fn uid() -> u32 {
    imp::uid()
}

/// The uid on the other end of a connected Unix socket — `SO_PEERCRED`
/// on Linux, `getpeereid` on macOS and the BSDs. The kernel answers, not
/// the peer, so it is evidence rather than a claim.
///
/// Takes the stream, not a descriptor: the raw fd is this module's to
/// handle, like every other platform detail here
/// (`boundaries.own-the-interface`).
#[cfg(unix)]
pub fn peer_uid(stream: &std::os::unix::net::UnixStream) -> io::Result<u32> {
    use std::os::unix::io::AsRawFd;
    imp::peer_uid(stream.as_raw_fd())
}

/// This process's stdout and stderr, moved aside and replaced by one pipe:
/// the protocol channel's way of keeping the real stdout for itself
/// (`protocol::install`).
#[cfg(unix)]
pub struct DivertedStdio {
    /// What fd 1 was before the diversion.
    pub stdout: std::fs::File,
    /// What fd 2 was before the diversion.
    pub stderr: std::fs::File,
    /// The pipe's read end: every byte written to fd 1 or fd 2 since.
    pub reader: std::fs::File,
}

/// Keep the current stdout and stderr (as duplicated descriptors), then
/// make fd 1 and fd 2 the write end of a new pipe. All of the descriptors
/// handed back are close-on-exec, so a child process holds none of them.
#[cfg(unix)]
pub fn divert_stdio() -> io::Result<DivertedStdio> {
    imp::divert_stdio()
}

/// Put the kept stdout and stderr back onto fd 1 and fd 2, which closes
/// the pipe's last write end in this process.
#[cfg(unix)]
pub fn restore_stdio(stdout: &std::fs::File, stderr: &std::fs::File) -> io::Result<()> {
    imp::restore_stdio(stdout, stderr)
}

/// The process umask, narrowed to `mask` for as long as the returned
/// value lives.
///
/// `umask(2)` is a property of the whole process, so the guard also
/// serialises: two threads narrowing at once would restore each other's
/// value. A file another thread creates inside the window comes out
/// more private than it asked for, which is the harmless direction, and
/// the window is one syscall long.
///
/// Used to close the moment between `bind(2)` creating a socket inode
/// with the ambient umask applied and the explicit `set_permissions`
/// that follows (A8).
#[cfg(unix)]
pub fn narrow_umask(mask: Mode) -> UmaskGuard {
    let serialised = UMASK_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    UmaskGuard {
        previous: imp::set_umask(mask),
        _serialised: serialised,
    }
}

/// The file-mode type this platform's `umask(2)` speaks — `u32` on
/// Linux, `u16` on the BSDs. Aliased here so nothing above `procs`
/// names `libc`, and so neither width needs a cast one of the two
/// platforms calls unnecessary.
#[cfg(unix)]
pub use imp::Mode;

/// Serialises the window in [`narrow_umask`]: the umask is process-wide,
/// so two threads narrowing at once would restore each other's value.
#[cfg(unix)]
static UMASK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What [`narrow_umask`] returns: the previous umask is restored when
/// this is dropped, and nothing else may narrow it in the meantime.
#[cfg(unix)]
#[derive(Debug)]
pub struct UmaskGuard {
    previous: Mode,
    _serialised: std::sync::MutexGuard<'static, ()>,
}

#[cfg(unix)]
impl Drop for UmaskGuard {
    fn drop(&mut self) {
        imp::set_umask(self.previous);
    }
}

/// Has this process run out of file descriptors?
///
/// The one accept failure that does not pass on a retry: retrying at
/// full speed is a hot loop that starves the very handlers trying to
/// close theirs (A9). Everything else — a peer that went away, an
/// interrupted syscall — is transient.
pub fn out_of_descriptors(error: &io::Error) -> bool {
    imp::out_of_descriptors(error)
}

/// Is this the write error a closed pty gives?
///
/// A terminal whose pane was closed fails the next write with `EIO`, not
/// `EPIPE` (herdr pane close, SIGHUP ignored). `EIO` alone is only a
/// necessary condition: a disk fails with it too, so pair it with
/// [`stdout_is_regular_file`]. Always false off unix.
pub fn closed_terminal(error: &io::Error) -> bool {
    imp::closed_terminal(error)
}

/// Is standard output a regular file (a redirect to disk)? `fstat` works on
/// a hung-up pty where `isatty` can fail. Always false off unix.
pub fn stdout_is_regular_file() -> bool {
    imp::stdout_is_regular_file()
}

/// The parent of this process, when the platform can say.
pub fn parent_pid() -> Option<u32> {
    imp::parent_pid()
}

/// Arrange for `kill_tree` to reach everything the command spawns. Every
/// subprocess greenlift waits on goes through here.
pub fn own_process_group(command: &mut Command) {
    imp::own_process_group(command);
}

/// Like [`own_process_group`], for a verification check: the child also
/// leaves the controlling terminal (SPEC §29). On Unix it starts its own
/// session (`setsid`), so it is its own process group (`pgid == pid`) and
/// has no controlling terminal: a check that opens `/dev/tty` to ask a
/// question gets an error at once instead of a SIGTTIN that stops it until
/// its timeout (relais#383). Never combined with `process_group(0)`: a
/// group leader cannot call `setsid`. Pair it with a null stdin.
pub fn own_session(command: Command) -> Command {
    imp::own_session(command)
}

/// The soft `RLIMIT_NOFILE` of this process: how many file descriptors it
/// may hold. `None` when it is unlimited or the platform has none.
pub fn soft_open_file_limit() -> Option<u64> {
    #[cfg(unix)]
    {
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: `getrlimit` writes one `rlimit` through a valid pointer.
        let read = unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) };
        #[cfg_attr(
            target_pointer_width = "64",
            expect(
                clippy::useless_conversion,
                reason = "rlim_t is u64 here, narrower on some 32-bit targets"
            )
        )]
        let soft = u64::from(limit.rlim_cur);
        (read == 0 && limit.rlim_cur != libc::RLIM_INFINITY).then_some(soft)
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// An EMFILE error, as a spawn past the open-file limit returns it.
#[cfg(all(any(test, feature = "testing"), unix))]
pub fn out_of_files_error() -> io::Error {
    io::Error::from_raw_os_error(libc::EMFILE)
}

/// The OS error codes of a signal that was not delivered, one for each
/// [`SignalFailure`], for the tests that word them.
#[cfg(all(any(test, feature = "testing"), unix))]
pub mod signal_errno {
    pub const GONE: i32 = libc::ESRCH;
    pub const NOT_OURS: i32 = libc::EPERM;
    pub const REFUSED: i32 = libc::EINVAL;
}

/// A fresh pseudo-terminal for the verification terminal tests: its master
/// and its slave, neither made the caller's controlling terminal. Panics
/// when the machine has none, so a test fails rather than skips.
#[cfg(all(any(test, feature = "testing"), unix))]
pub fn open_test_pty() -> (std::os::fd::OwnedFd, std::os::fd::OwnedFd) {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    // ptsname returns a static buffer shared by every thread, and tests run
    // in parallel: one call at a time.
    static PTSNAME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = PTSNAME.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: plain libc calls on descriptors this function owns; ptsname's
    // buffer is copied while the lock is held.
    unsafe {
        let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        assert!(master >= 0, "posix_openpt: {}", io::Error::last_os_error());
        let master = OwnedFd::from_raw_fd(master);
        assert_eq!(libc::grantpt(master.as_raw_fd()), 0, "grantpt");
        assert_eq!(libc::unlockpt(master.as_raw_fd()), 0, "unlockpt");
        let name = libc::ptsname(master.as_raw_fd());
        assert!(!name.is_null(), "ptsname");
        let name = std::ffi::CStr::from_ptr(name).to_owned();
        let slave = libc::open(name.as_ptr(), libc::O_RDWR | libc::O_NOCTTY);
        assert!(slave >= 0, "open slave: {}", io::Error::last_os_error());
        (master, OwnedFd::from_raw_fd(slave))
    }
}

/// For the verification terminal tests: the spawned child starts a new
/// session and takes its stdin, a pseudo-terminal slave, as its controlling
/// terminal, the way an interactive shell holds one; its group is then the
/// terminal's foreground group.
#[cfg(all(any(test, feature = "testing"), unix))]
pub fn take_terminal_on_spawn(mut command: Command) -> Command {
    use std::os::unix::process::CommandExt;
    // SAFETY: setsid and ioctl are async-signal-safe; stdin is already the
    // slave when this runs.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command
}

/// The CPU time the live processes of group `pgid` have used so far, from
/// one `ps` sample: what tells a silent check that computes from one that
/// sleeps (SPEC §29, heartbeat). `None` when the platform has no `ps`, the
/// sample failed, or no process of the group is left. The figure is the sum
/// over the group's present members, so it can drop when a member exits; a
/// reader compares it with the previous sample and calls only a rise
/// progress.
pub fn group_cpu_time(pgid: u32) -> Option<Duration> {
    #[cfg(unix)]
    {
        sample_group_cpu(
            Path::new("ps"),
            &["-A", "-o", "pgid=,time="],
            pgid,
            PS_SAMPLE_TIMEOUT,
        )
    }
    #[cfg(not(unix))]
    {
        let _ = pgid;
        None
    }
}

/// How long one `ps` sample may take before it is given up as "no sample".
/// A twelfth of the 60 s heartbeat interval: the heartbeat thread is joined
/// when its check ends, so a hung `ps` must not outlast a beat.
#[cfg(unix)]
const PS_SAMPLE_TIMEOUT: Duration = Duration::from_secs(5);

/// Run `program args` under [`wait_for_exit`] with `timeout` as its wall
/// clock, its output read on a helper thread: past the bound the process
/// group is killed and reaped and the answer is `None`, so a hanging `ps`
/// never holds the caller. Only a clean exit is a sample.
#[cfg(unix)]
fn sample_group_cpu(
    program: &Path,
    args: &[&str],
    pgid: u32,
    timeout: Duration,
) -> Option<Duration> {
    use std::io::Read;
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    own_process_group(&mut command);
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    // The group is killed when the wait ends, so the pipe reaches end of
    // file and this thread returns on every path.
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let supervised = wait_for_exit(&mut child, timeout, None);
    let bytes = reader.join().ok()?;
    match supervised.ok()?.ended {
        Ended::Exited(0) => sum_group_cpu(&String::from_utf8_lossy(&bytes), pgid),
        _ => None,
    }
}

/// The CPU time of group `pgid` in the text of `ps -A -o pgid=,time=`:
/// the sum of its rows, `None` when it has none.
pub fn sum_group_cpu(table: &str, pgid: u32) -> Option<Duration> {
    let mut total = None;
    for line in table.lines() {
        let mut fields = line.split_whitespace();
        let (Some(group), Some(time)) = (fields.next(), fields.next()) else {
            continue;
        };
        if group.parse::<u32>().ok() != Some(pgid) {
            continue;
        }
        if let Some(used) = parse_cpu_time(time) {
            total = Some(total.unwrap_or(Duration::ZERO) + used);
        }
    }
    total
}

/// A `ps` CPU time: `[[DD-]HH:]MM:SS` on Linux, `[H:]MM:SS.cc` on macOS.
pub fn parse_cpu_time(text: &str) -> Option<Duration> {
    let (days, clock) = match text.split_once('-') {
        Some((days, clock)) => (days.parse::<u64>().ok()?, clock),
        None => (0, text),
    };
    let mut seconds = 0.0_f64;
    for part in clock.split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
    }
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some(Duration::from_secs(days * 86_400) + Duration::from_secs_f64(seconds))
}

/// Kill the child and everything it spawned: a harness that started its
/// own children must not survive the kill (SPEC §23 cancellation).
pub fn kill_tree(child: &mut Child) -> io::Result<()> {
    match kill_group(child.id()) {
        GroupKill::Killed | GroupKill::NothingLeft => Ok(()),
        // The group refused the signal; the direct child is still ours
        // to stop, and its failure is the caller's to see.
        GroupKill::Refused { detail } => child
            .kill()
            .map_err(|e| io::Error::new(e.kind(), format!("{detail}; child: {e}"))),
    }
}

/// Kill a whole process group by its id — which, for everything greenlift
/// spawns, is the child's own PID (`own_process_group`). Reported rather
/// than returned as a bare `io::Result` because "there was nothing left
/// to kill" is the ordinary outcome, not an error.
///
/// The leader may already have been reaped when this is called: a group
/// outlives its leader for as long as any member is in it, which is the
/// whole point — a backgrounded grandchild holding the stdout pipe is
/// exactly what this reaches. The reaped PID could in principle be
/// recycled AND made a group leader by an unrelated process between the
/// reap and this call; that window is microseconds wide and is the same
/// documented limit as `alive` (C6).
pub fn kill_group(pgid: u32) -> GroupKill {
    // 0 is the caller's own group and 1 is init's: `kill(-1, …)` means
    // every process this user owns. Neither is ever a group greenlift made,
    // so nothing is signalled and the answer is `NothingLeft`.
    if pgid <= 1 {
        return GroupKill::NothingLeft;
    }
    imp::kill_group(pgid)
}

/// Bytes available to this user (`statvfs`'s `f_bavail` times the
/// fragment size) on the filesystem holding `path`, which must exist.
/// `None` where it cannot be asked: Windows, or a path `statvfs` refuses.
#[cfg(unix)]
pub fn available_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `c_path` is a valid NUL-terminated string and `stat` is a
    // zeroed out-parameter that `statvfs` fills in.
    unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c_path.as_ptr(), &mut stat) != 0 {
            return None;
        }
        // The fields are 32 bits wide on some unixes and 64 on others.
        #[cfg_attr(
            target_pointer_width = "64",
            expect(
                clippy::useless_conversion,
                reason = "on 64-bit targets `f_frsize` (and `f_bavail` on Linux) is already u64"
            )
        )]
        Some(u64::from(stat.f_bavail).saturating_mul(u64::from(stat.f_frsize)))
    }
}

/// See the unix definition: nothing can be asked here.
#[cfg(not(unix))]
pub fn available_bytes(_path: &Path) -> Option<u64> {
    None
}

/// Whether any member of the process group `pgid` still runs, and is the
/// group that was recorded. A group is identified by its leader's pid AND
/// the leader's start time (`leader_started`, from [`start_time`] at the
/// moment the group was bound): when the leader is visible and started at
/// another time, the pid was recycled and the group is not ours, whatever
/// else runs under that number. `kill(-pgid, 0)` then asks whether a member
/// is left; a group outlives its leader while any member is in it, so the
/// leader's own pid cannot answer that. `EPERM` means the group exists and
/// is not ours to signal, which is the same as gone. Windows has no process
/// groups to ask about, so it asks after the root process alone.
pub fn group_alive(pgid: u32, leader_started: Option<&str>) -> bool {
    if pgid <= 1 {
        return false;
    }
    if let (Some(recorded), Some(now)) = (leader_started, start_time(pgid)) {
        if recorded != now {
            return false;
        }
    }
    imp::group_alive(pgid)
}

/// Whether `pid` is still the process that started at `started`: it is
/// there, it is ours to signal, and its start time is the one recorded. A
/// start time that was not recorded (`None`: the platform has no reader)
/// leaves existence as the only evidence.
pub fn same_process(pid: u32, started: Option<&str>) -> bool {
    if pid == 0 || !imp::signalable(pid) {
        return false;
    }
    match started {
        Some(recorded) => start_time(pid).as_deref() == Some(recorded),
        None => true,
    }
}

/// Ask a whole process group to stop, or force it to. The group is
/// identified first ([`group_alive`]): a group that is gone, or whose
/// leader pid now belongs to another process, is never signalled.
/// Windows has no gentler request than the tree kill, so there both are
/// the same.
pub fn stop_group(pgid: u32, leader_started: Option<&str>, kind: SignalKind) -> GroupKill {
    if !group_alive(pgid, leader_started) {
        return GroupKill::NothingLeft;
    }
    match kind {
        SignalKind::Terminate => imp::terminate_group(pgid),
        SignalKind::Kill => imp::kill_group(pgid),
    }
}

/// What killing the worker's process group found. Recorded on the
/// `ProcessEnd`: a survivor greenlift could not stop is a fact about the
/// machine the run happened on, not something to discard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupKill {
    /// The group was empty: the child took everything it spawned with it.
    NothingLeft,
    /// Survivors were signalled — a backgrounded grandchild, an MCP
    /// server, a `npm run dev &`.
    Killed,
    /// The kill itself failed, or a session kill could not confirm that
    /// nothing is left. Any survivor is still running.
    Refused { detail: String },
}

impl GroupKill {
    /// Why something may still be running, when the kill says so.
    pub fn refusal(&self) -> Option<&str> {
        match self {
            Self::NothingLeft | Self::Killed => None,
            Self::Refused { detail } => Some(detail),
        }
    }

    /// One line for a receipt or a log.
    pub fn describe(&self) -> String {
        match self {
            Self::NothingLeft => "process group: nothing left to kill".to_string(),
            Self::Killed => "process group: survivors killed".to_string(),
            Self::Refused { detail } => format!("kill refused: {detail}"),
        }
    }
}

/// Whether everything the child wrote was captured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Captured {
    /// Both pipes reached end of file: this is everything that was written.
    Complete,
    /// A pipe was still open after the process group was killed and the
    /// drain grace elapsed or a second signal ended the wait — something
    /// inherited it and survived — or a read failed. What was read is kept; the rest is lost.
    Partial { detail: String },
}

impl Captured {
    pub fn is_complete(&self) -> bool {
        matches!(self, Self::Complete)
    }
}

/// Clone one regular file copy-on-write: `clonefile(2)` on macOS,
/// `FICLONE` on Linux, `Unsupported` elsewhere. Never copies bytes.
pub fn clone_file(src: &Path, dst: &Path) -> io::Result<()> {
    imp::clone_file(src, dst)
}

/// Does the platform clone a whole directory in one call (macOS)? When it
/// does not, the caller walks the tree and clones file by file.
pub const CLONES_DIRECTORIES: bool = cfg!(target_os = "macos");

/// Clone a directory tree in one call, symlinks kept as links. Only
/// meaningful where [`CLONES_DIRECTORIES`] is true.
pub fn clone_directory(src: &Path, dst: &Path) -> io::Result<()> {
    imp::clone_directory(src, dst)
}

/// Is `error` the filesystem saying it cannot clone (another volume, no
/// reflink support, an old kernel) rather than a real failure?
pub fn clone_unsupported(error: &io::Error) -> bool {
    imp::clone_unsupported(error)
}

/// An exclusive lock the KERNEL holds on a file for as long as the
/// holder lives, and releases however it dies — SIGKILL, a panic, a
/// power cut. `flock(LOCK_EX|LOCK_NB)` on Unix, `LockFile` on Windows,
/// which locks a byte range exclusively and fails immediately rather
/// than waiting — the same contract, spelled twice.
///
/// The file's CONTENT is never locked, on either platform: the Windows
/// lock covers one byte far past end-of-file, because its byte-range
/// locks are mandatory and a lock over the content would stop anybody
/// else reading the PID written there.
///
/// The lock belongs to the open file description, and `fork` copies
/// the descriptor: a process spawned while the lock is held owns a copy
/// until it `exec`s (Rust opens files close-on-exec). Closing the file
/// alone would leave the lock held for that window, so `drop` unlocks
/// explicitly first (`flock(LOCK_UN)` acts on the description, so every
/// copy is released at once; Windows has no fork-copy window and
/// unlocks the same byte range for one contract). Only a process that
/// is killed, or one that drops a forked copy of a held `LockFile`
/// itself, ends the lock any other way; the latter would release the
/// parent's lock early, and nothing forks and then runs this `Drop`.
///
/// This is what makes coordinator election atomic (SPEC §23: "atomically
/// elect one coordinator"). A PID written into a file is not: after a
/// SIGKILL the file stays, the PID gets recycled by an unrelated
/// process, and every later `greenlift run` reads a live PID and refuses to
/// elect until somebody deletes the file by hand. With the lock, the
/// file's content is informational and the question "is a coordinator
/// serving?" is answered by the kernel.
#[derive(Debug)]
pub struct LockFile {
    file: std::fs::File,
}

impl LockFile {
    /// Take the lock without blocking. `Ok(None)` = somebody else holds
    /// it (a live coordinator); `Err` = the file could not be opened or
    /// locked at all. The lock is released as soon as the returned value
    /// is dropped, even while a forked child still holds a copy of the
    /// descriptor, and by the kernel if this process dies holding it.
    pub fn try_acquire(path: &Path) -> io::Result<Option<Self>> {
        Self::try_acquire_with(path, std::fs::OpenOptions::new())
    }

    /// [`LockFile::try_acquire`], with the file created 0600 on Unix. A lock
    /// file that already exists keeps its mode: only creation sets it.
    pub fn try_acquire_private(path: &Path) -> io::Result<Option<Self>> {
        #[cfg(unix)]
        let options = {
            use std::os::unix::fs::OpenOptionsExt;
            let mut options = std::fs::OpenOptions::new();
            options.mode(0o600);
            options
        };
        #[cfg(not(unix))]
        let options = std::fs::OpenOptions::new();
        Self::try_acquire_with(path, options)
    }

    fn try_acquire_with(
        path: &Path,
        mut options: std::fs::OpenOptions,
    ) -> io::Result<Option<Self>> {
        let file = options
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)?;
        if imp::try_lock_exclusive(&file)? {
            Ok(Some(Self { file }))
        } else {
            Ok(None)
        }
    }

    /// Record who holds it. Informational only — `greenlift coordinator
    /// status` and a human reading the state directory — never the
    /// election's evidence.
    pub fn write_pid(&mut self) -> io::Result<()> {
        use std::io::{Seek, SeekFrom, Write};
        self.file.set_len(0)?;
        self.file.seek(SeekFrom::Start(0))?;
        write!(self.file, "{}", std::process::id())?;
        self.file.flush()
    }
}

impl Drop for LockFile {
    /// Release the lock now, while the file is still open, rather than
    /// when the last copy of the descriptor closes. A failure is ignored:
    /// the close that follows releases the lock anyway.
    fn drop(&mut self) {
        imp::unlock(&self.file);
    }
}

/// Why a supervised run could not be carried out. A process that RAN
/// and failed is a `ProcessEnd` with a non-zero status; this is the
/// launch itself going wrong, which is never a worker's fault.
#[derive(Debug)]
pub enum RunError {
    Spawn(io::Error),
    Wait(io::Error),
    /// The thread draining this pipe panicked; the output is lost, so
    /// the run cannot be reported as a completed attempt.
    ReaderPanicked(&'static str),
    /// The prompt could not be handed to the process in full. The worker
    /// ran on something other than what it was asked to do, so the
    /// attempt is interrupted — never completed (SPEC §9).
    PromptWrite(io::Error),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Spawn(e) => write!(f, "spawn: {e}"),
            Self::Wait(e) => write!(f, "wait: {e}"),
            Self::ReaderPanicked(pipe) => write!(f, "{pipe} reader panicked"),
            Self::PromptWrite(e) => write!(f, "the prompt was not written in full: {e}"),
        }
    }
}

impl std::error::Error for RunError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn(e) | Self::Wait(e) | Self::PromptWrite(e) => Some(e),
            Self::ReaderPanicked(_) => None,
        }
    }
}

/// How a supervised process ended — one answer, not three booleans and
/// an `Option` that had to be read together. `exit_code: None,
/// timed_out: false, cancelled: false` used to mean "died on a signal",
/// which every caller had to know and two of them got wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
    /// Ran to completion and reported this status.
    Exited(i32),
    /// The wall clock ran out and the process group was killed.
    TimedOut,
    /// A cancellation request arrived and the process group was killed.
    Cancelled,
    /// Died on a signal without reporting a status.
    Signalled,
}

impl Ended {
    /// Did it run to completion and report success? The only end that
    /// can carry a usable result.
    pub fn succeeded(self) -> bool {
        matches!(self, Self::Exited(0))
    }

    /// How it ended, for a log line or a receipt.
    pub fn describe(self) -> String {
        match self {
            Self::Exited(code) => format!("exit {code}"),
            Self::TimedOut => "timed out".to_string(),
            Self::Cancelled => "cancelled".to_string(),
            Self::Signalled => "no exit status".to_string(),
        }
    }
}

/// How a process run ended, with everything it wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessEnd {
    pub ended: Ended,
    pub stdout: String,
    pub stderr: String,
    /// What killing the process group after the child ended found: a
    /// backgrounded grandchild is a fact about this launch, and the
    /// result of stopping it is recorded rather than discarded. For
    /// [`run_session_with_timeout`] it covers the whole session.
    pub group: GroupKill,
    /// Whether the pipes reached end of file within the drain grace.
    pub captured: Captured,
}

/// How long a pipe may keep being drained after the child ended and its
/// process group was killed. Readers stop at end of file, which normally
/// arrives the instant the last writer goes; a descendant that survived
/// the kill and holds the pipe open must not hold the run open with it. It
/// bounds each wait, for stdout, stderr and stdin in turn; after greenlift
/// killed the child, a second signal ends a wait sooner
/// ([`receive_unless_stopped`]).
const PIPE_DRAIN_GRACE: Duration = Duration::from_secs(5);

/// How long [`receive_unless_stopped`] receives between two looks at its stop.
const PIPE_DRAIN_STEP: Duration = Duration::from_millis(50);

/// Why a pipe's thread sent nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unreceived {
    /// [`PIPE_DRAIN_GRACE`] passed.
    GraceElapsed,
    /// The stop was raised after greenlift killed the child.
    Stopped,
    /// The thread ended without sending: it panicked.
    Disconnected,
}

/// Wait up to [`PIPE_DRAIN_GRACE`] for what a pipe's thread sends. After
/// greenlift killed the child, `stop` also ends the wait; it is asked only
/// after a step of receiving, so a result already sent is still taken. A child
/// that ended by itself has the full grace: its output may be the answer.
fn receive_unless_stopped<T>(
    done: &Receiver<T>,
    ended: Ended,
    stop: fn() -> bool,
) -> Result<T, Unreceived> {
    let killed = match ended {
        Ended::TimedOut | Ended::Cancelled => true,
        Ended::Exited(_) | Ended::Signalled => false,
    };
    let started = Instant::now();
    loop {
        let left = PIPE_DRAIN_GRACE.saturating_sub(started.elapsed());
        match done.recv_timeout(left.min(PIPE_DRAIN_STEP)) {
            Ok(sent) => return Ok(sent),
            Err(RecvTimeoutError::Disconnected) => return Err(Unreceived::Disconnected),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if killed && stop() {
            return Err(Unreceived::Stopped);
        }
        if started.elapsed() >= PIPE_DRAIN_GRACE {
            return Err(Unreceived::GraceElapsed);
        }
    }
}

/// Runs a command with a wall timeout, streaming stdout+stderr into one
/// captured buffer. Reader threads own the pipes (a blocking read in the
/// wait loop would stall the timeout until the child spoke again); the
/// whole process group is killed once the child has ended, however it
/// ended, before the pipes are drained. On timeout or cancellation the
/// launch counts as interrupted, never as a completed attempt.
pub fn run_with_timeout(
    mut command: Command,
    wall_timeout: Duration,
    stdin_bytes: Option<Vec<u8>>,
    cancel: Option<&AtomicBool>,
) -> Result<ProcessEnd, RunError> {
    own_process_group(&mut command);
    run_prepared(
        command,
        wall_timeout,
        stdin_bytes,
        cancel,
        |_| None,
        OnCancel::Kill,
        Pace::DEFAULT,
    )
    .map(|(end, _polls)| end)
}

/// [`run_with_timeout`] cancelled by [`interrupt::flag`], for a `git` or a
/// probe the signal ends at once. A second signal of the same kind is only
/// recorded until the run ends, its pipe drain included: ending this process
/// then would leave the child, in a group of its own, running.
pub fn run_interruptible(
    command: Command,
    wall_timeout: Duration,
    stdin_bytes: Option<Vec<u8>>,
) -> Result<ProcessEnd, RunError> {
    let _reading = interrupt::reading();
    run_with_timeout(command, wall_timeout, stdin_bytes, Some(interrupt::flag()))
}

/// [`run_with_timeout`] for a command that only reads: a cancel asks its
/// process group to end first (SIGTERM), so git removes its own lock files
/// (though a SIGTERM or SIGINT during its ref writes can leave a 0-byte lock,
/// and on SIGKILL it removes none),
/// and kills what is left [`CANCEL_GRACE`] later, or at once on a second
/// interrupt ([`interrupt::second_asked`]). The wall still kills at once.
pub fn run_read_with_timeout(
    mut command: Command,
    wall_timeout: Duration,
    cancel: &AtomicBool,
) -> Result<ProcessEnd, RunError> {
    own_process_group(&mut command);
    // A second Ctrl-C during the grace must not end this process before the
    // SIGKILL: `terminate_and_wait` kills at once instead.
    let _reading = interrupt::reading();
    run_prepared(
        command,
        wall_timeout,
        None,
        Some(cancel),
        |_| None,
        OnCancel::TerminateThenKill,
        Pace::DEFAULT,
    )
    .map(|(end, _polls)| end)
}

/// How long a cancelled read has between SIGTERM and SIGKILL.
const CANCEL_GRACE: Duration = Duration::from_secs(1);

/// How a cancel stops the process group.
#[derive(Debug, Clone, Copy)]
enum OnCancel {
    /// SIGKILL at once.
    Kill,
    /// SIGTERM, then SIGKILL to what still runs [`CANCEL_GRACE`] later, or at
    /// once on a second interrupt.
    TerminateThenKill,
}

/// SIGTERM to the group `child` leads, then a wait until it is empty,
/// [`CANCEL_GRACE`] has passed or a second interrupt came. A refused or missed SIGTERM is left to the
/// SIGKILL that follows.
fn terminate_and_wait(
    child: &mut std::process::Child,
    pace: Pace,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    let pgid = child.id();
    imp::terminate_group(pgid);
    let asked = Instant::now();
    let mut reaped = None;
    while asked.elapsed() < CANCEL_GRACE && !interrupt::second_asked() {
        // Reaped as soon as it ends: a zombie leader keeps its group.
        if reaped.is_none() {
            reaped = child.try_wait()?;
        }
        if reaped.is_some() && !group_alive(pgid, None) {
            break;
        }
        std::thread::sleep(pace.cap);
    }
    Ok(reaped)
}

/// [`run_with_timeout`] for a command whose own children start process groups
/// of their own: it runs in a session of its own ([`own_session`]), and at
/// the wall or on a cancel every process of that session is killed, not its
/// group alone. A
/// child that started a session of its own survives. What the kill left
/// running is `GroupKill::Refused` on the end's `group`. On Windows the tree
/// kill already reaches across groups; elsewhere than Linux and macOS there
/// is no process list, and the group alone is killed.
///
/// The command must not also ask for a process group: a group leader cannot
/// `setsid`.
pub fn run_session_with_timeout(
    command: Command,
    wall_timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<ProcessEnd, RunError> {
    run_prepared(
        own_session(command),
        wall_timeout,
        None,
        cancel,
        kill_session,
        OnCancel::Kill,
        Pace::DEFAULT,
    )
    .map(|(end, _polls)| end)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
use session_kill::kill_session;

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn kill_session(_leader: u32) -> Option<String> {
    None
}

/// The body of [`run_with_timeout`], [`run_read_with_timeout`] and
/// [`run_session_with_timeout`]: `command` already has its group or session.
/// `when_stopped` runs on a timeout or a cancel, and `pace` times the wait,
/// as in [`wait_then_kill`]; the count beside the end is its polls.
fn run_prepared(
    mut command: Command,
    wall_timeout: Duration,
    stdin_bytes: Option<Vec<u8>>,
    cancel: Option<&AtomicBool>,
    when_stopped: fn(u32) -> Option<String>,
    on_cancel: OnCancel,
    pace: Pace,
) -> Result<(ProcessEnd, u32), RunError> {
    command.stdin(
        stdin_bytes
            .as_ref()
            .map_or(Stdio::null(), |_| Stdio::piped()),
    );
    command.stdout(Stdio::piped());
    command.stderr(Stdio::piped());
    let mut child = command.spawn().map_err(RunError::Spawn)?;

    let prompt = stdin_bytes.map(|bytes| {
        let mut stdin = child.stdin.take().expect("stdin is piped when bytes exist");
        let (sent, done) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let written = stdin.write_all(&bytes).and_then(|()| stdin.flush());
            // The receiver is gone only if the run gave up waiting, which
            // it already recorded; there is nobody left to tell.
            let _ = sent.send(written);
        });
        done
    });

    // Each reader holds a sender of the wake channel until its pipe ends, so
    // the channel disconnects when both have.
    let (reading, output_ended) = std::sync::mpsc::channel();
    let stdout = drain(
        child.stdout.take().expect("stdout piped"),
        "stdout",
        reading.clone(),
    );
    let stderr = drain(
        child.stderr.take().expect("stderr piped"),
        "stderr",
        reading,
    );

    let (supervised, polls) = wait_then_kill(
        &mut child,
        wall_timeout,
        cancel,
        when_stopped,
        Some(output_ended),
        on_cancel,
        pace,
    )
    .map_err(RunError::Wait)?;
    // The group is already dead (`wait_then_kill` kills it before reaping),
    // so a pipe still open is held by a survivor: give it the grace, then
    // take what was read.
    let stdout = stdout.collect(supervised.ended, interrupt::second_asked)?;
    let stderr = stderr.collect(supervised.ended, interrupt::second_asked)?;
    let captured = match (stdout.captured, stderr.captured) {
        (Captured::Complete, Captured::Complete) => Captured::Complete,
        (Captured::Partial { detail }, Captured::Complete)
        | (Captured::Complete, Captured::Partial { detail }) => Captured::Partial { detail },
        (Captured::Partial { detail }, Captured::Partial { detail: other }) => Captured::Partial {
            detail: format!("{detail}; {other}"),
        },
    };
    if let Some(done) = prompt {
        prompt_delivered(done, supervised.ended, interrupt::second_asked)?;
    }
    let end = ProcessEnd {
        ended: supervised.ended,
        stdout: String::from_utf8_lossy(&stdout.bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr.bytes).into_owned(),
        group: supervised.group,
        captured,
    };
    Ok((end, polls))
}

/// Did the whole prompt reach the process? A write that failed or never
/// finished means the worker read something other than the prompt, which
/// interrupts the attempt (SPEC §9) — except when the process was killed,
/// where a broken pipe is the kill and the kill is already the outcome.
fn prompt_delivered(
    done: std::sync::mpsc::Receiver<io::Result<()>>,
    ended: Ended,
    stop: fn() -> bool,
) -> Result<(), RunError> {
    let outcome = match receive_unless_stopped(&done, ended, stop) {
        Ok(written) => written,
        Err(Unreceived::GraceElapsed) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("the process never read it (waited {PIPE_DRAIN_GRACE:?} after it ended)"),
        )),
        // Only after greenlift killed the process, so the kill is the outcome.
        Err(Unreceived::Stopped) => return Ok(()),
        Err(Unreceived::Disconnected) => return Err(RunError::ReaderPanicked("stdin")),
    };
    match (outcome, ended) {
        (Ok(()), _) => Ok(()),
        (Err(e), Ended::Exited(_) | Ended::Signalled) => Err(RunError::PromptWrite(e)),
        // Killed by the wall clock or a cancellation: the pipe broke
        // because greenlift stopped the process, and that is the outcome
        // already being reported.
        (Err(_), Ended::TimedOut | Ended::Cancelled) => Ok(()),
    }
}

/// A pipe being drained by its own thread, with the bytes read so far
/// reachable even if the thread is still blocked on a survivor.
struct Draining {
    name: &'static str,
    bytes: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    done: std::sync::mpsc::Receiver<io::Result<()>>,
}

/// What one pipe yielded.
struct Drained {
    bytes: Vec<u8>,
    captured: Captured,
}

/// Drain `pipe` on a thread of its own. `reading` is never sent on: it is
/// dropped when the pipe is done with, which is the signal.
fn drain(
    pipe: impl std::io::Read + Send + 'static,
    name: &'static str,
    reading: Sender<Infallible>,
) -> Draining {
    let bytes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let into = std::sync::Arc::clone(&bytes);
    let (sent, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let read = read_to_end(pipe, &into);
        // Nobody to tell is nobody to tell: the run already gave this
        // pipe up as partial and recorded it.
        let _ = sent.send(read);
        drop(reading);
    });
    Draining { name, bytes, done }
}

impl Draining {
    /// Wait for the pipe's end ([`receive_unless_stopped`]), then take
    /// whatever was read. A reader that panicked loses its pipe entirely,
    /// which is a runner failure.
    fn collect(self, ended: Ended, stop: fn() -> bool) -> Result<Drained, RunError> {
        let captured = match receive_unless_stopped(&self.done, ended, stop) {
            Ok(Ok(())) => Captured::Complete,
            Ok(Err(e)) => Captured::Partial {
                detail: format!("{} could not be read in full: {e}", self.name),
            },
            Err(Unreceived::GraceElapsed) => Captured::Partial {
                detail: format!(
                    "{} was still open {PIPE_DRAIN_GRACE:?} after the process group was killed; \
                     a surviving descendant holds it",
                    self.name
                ),
            },
            Err(Unreceived::Stopped) => Captured::Partial {
                detail: format!(
                    "{} was still open when a second signal ended the wait after the process \
                     group was killed; a surviving descendant may hold it",
                    self.name
                ),
            },
            Err(Unreceived::Disconnected) => return Err(RunError::ReaderPanicked(self.name)),
        };
        // Poisoning means the reader panicked mid-write; the bytes it did
        // append are still the child's output, and the panic is reported
        // by the disconnected channel above, not hidden here.
        let bytes = match self.bytes.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        Ok(Drained { bytes, captured })
    }
}

/// How a supervised child ended, and what became of the group it led.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Supervised {
    pub ended: Ended,
    pub group: GroupKill,
}

/// How often a waited-on child is polled: from `first_tick`, doubling to
/// `cap`.
#[derive(Debug, Clone, Copy)]
struct Pace {
    first_tick: Duration,
    cap: Duration,
}

impl Pace {
    /// A short git call (about 30 ms) is reaped within a few ms of its exit,
    /// which the session-start hook's dozens of calls add up, while a long
    /// check still costs one wakeup per 20 ms.
    const DEFAULT: Self = Self {
        first_tick: Duration::from_millis(1),
        cap: Duration::from_millis(20),
    };
}

/// Wait for a child under a wall clock and an optional cancel flag, then
/// kill its WHOLE process group — on every path, including a clean exit.
/// The one loop every subprocess in greenlift waits in.
///
/// The group kill is unconditional because a child that exits leaves its
/// descendants behind: a backgrounded `npm run dev &`, an MCP server, a
/// `cargo test` grandchild. They inherit the pipes, so draining stdout
/// would block until THEY end — past the wall clock, holding a write
/// lease and a worktree (audit V1) — and a `cargo test` left running in a
/// worktree about to be removed is a corrupted verification.
///
/// The kill happens before the child is reaped wherever possible, so the
/// group id is still the pid the OS has reserved for it.
pub fn wait_for_exit(
    child: &mut std::process::Child,
    wall_timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> std::io::Result<Supervised> {
    wait_then_kill(
        child,
        wall_timeout,
        cancel,
        |_| None,
        None,
        OnCancel::Kill,
        Pace::DEFAULT,
    )
    .map(|(supervised, _polls)| supervised)
}

/// The body of [`wait_for_exit`]. On a timeout or a cancel `when_stopped` is
/// given the child's pid after the group kill and before the child is reaped; what it answers
/// is why something may still be running.
///
/// `output_ended` disconnects when the child's pipes have both ended, which
/// is usually the child exiting: the wait then checks it at once and starts
/// over from the first tick. The number returned counts the polls.
fn wait_then_kill(
    child: &mut std::process::Child,
    wall_timeout: Duration,
    cancel: Option<&AtomicBool>,
    when_stopped: fn(u32) -> Option<String>,
    mut output_ended: Option<Receiver<Infallible>>,
    on_cancel: OnCancel,
    pace: Pace,
) -> std::io::Result<(Supervised, u32)> {
    enum Stopped {
        OnItsOwn,
        Cancelled,
        TimedOut,
    }
    let started = Instant::now();
    let mut reaped = None;
    let mut tick = pace.first_tick;
    let mut polls: u32 = 0;
    let stopped = loop {
        polls = polls.saturating_add(1);
        if let Some(status) = child.try_wait()? {
            reaped = Some(status);
            break Stopped::OnItsOwn;
        }
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            break Stopped::Cancelled;
        }
        if started.elapsed() >= wall_timeout {
            break Stopped::TimedOut;
        }
        match output_ended.as_ref().map(|wake| wake.recv_timeout(tick)) {
            Some(Ok(never)) => match never {},
            Some(Err(RecvTimeoutError::Disconnected)) => {
                // Dropped here: a disconnected channel answers at once, and
                // waiting on it again would spin.
                output_ended = None;
                tick = pace.first_tick;
                continue;
            }
            Some(Err(RecvTimeoutError::Timeout)) => {}
            None => std::thread::sleep(tick),
        }
        tick = (tick * 2).min(pace.cap);
    };
    if let (Stopped::Cancelled, OnCancel::TerminateThenKill) = (&stopped, on_cancel) {
        reaped = terminate_and_wait(child, pace)?;
    }
    let mut group = kill_group(child.id());
    if matches!(stopped, Stopped::TimedOut | Stopped::Cancelled) {
        if let Some(left) = when_stopped(child.id()) {
            let detail = match group.refusal() {
                Some(refused) => format!("{refused}; {left}"),
                None => left,
            };
            group = GroupKill::Refused { detail };
        }
    }
    let status = match reaped {
        Some(status) => status,
        None => child.wait()?,
    };
    let ended = match stopped {
        // A killed process has no usable status: interrupted, never a
        // completed attempt. Decided here, not read from the status —
        // Windows reports a terminated process as exit 1, and 1 is a
        // usage error, not a kill.
        Stopped::Cancelled => Ended::Cancelled,
        Stopped::TimedOut => Ended::TimedOut,
        Stopped::OnItsOwn => match status.code() {
            Some(code) => Ended::Exited(code),
            None => Ended::Signalled,
        },
    };
    Ok((Supervised { ended, group }, polls))
}

/// Read a pipe to end of file, appending as it goes so a caller that
/// stops waiting still has what arrived.
fn read_to_end(mut pipe: impl std::io::Read, into: &std::sync::Mutex<Vec<u8>>) -> io::Result<()> {
    let mut chunk = [0u8; 8192];
    loop {
        let read = pipe.read(&mut chunk)?;
        if read == 0 {
            return Ok(());
        }
        match into.lock() {
            Ok(mut buffer) => buffer.extend_from_slice(&chunk[..read]),
            Err(poisoned) => poisoned.into_inner().extend_from_slice(&chunk[..read]),
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::Command;

    use super::GroupKill;

    /// The `pid_t` of `pid`, or `None` when it does not fit. A PID above
    /// `i32::MAX` cast with `as` is negative, and `kill(2)` reads a negative
    /// number as a process GROUP: `u32::MAX - 7` signalled group 8, which in
    /// a pod is the first shell (t35). No process has such a PID.
    fn pid_t(pid: u32) -> Option<libc::pid_t> {
        libc::pid_t::try_from(pid).ok()
    }

    pub fn alive(pid: u32) -> bool {
        let Some(target) = pid_t(pid) else {
            return false;
        };
        // SAFETY: signal 0 performs error checking only; no signal is sent.
        if unsafe { libc::kill(target, 0) } == 0 {
            return true;
        }
        // EPERM: the process EXISTS and belongs to someone else. Reading
        // that as dead let the coordinator free a lease whose worker was
        // running, and it is the honest reading Windows already gives for
        // ERROR_ACCESS_DENIED. Only ESRCH means gone.
        std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }

    /// macOS: `sysctl(KERN_PROC_PID)` fills a `kinfo_proc`, whose first
    /// member `kp_proc` begins with `p_starttime`, a `timeval` (i64
    /// seconds, i32 microseconds). `libc` ships no `kinfo_proc` for Apple
    /// targets, so the buffer is read raw at those two offsets.
    #[cfg(target_os = "macos")]
    pub fn start_time(pid: u32) -> Option<String> {
        let mut mib = [
            libc::CTL_KERN,
            libc::KERN_PROC,
            libc::KERN_PROC_PID,
            pid as libc::c_int,
        ];
        let mut size: libc::size_t = 0;
        // SAFETY: a size query with a null buffer; `mib` outlives the call.
        let sized = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                4,
                std::ptr::null_mut(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        if sized != 0 || size < 12 {
            return None;
        }
        let mut buffer = vec![0u8; size];
        // SAFETY: `buffer` is `size` writable bytes; the kernel writes at
        // most `size` and updates it to the length written.
        let read = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                4,
                buffer.as_mut_ptr().cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        if read != 0 || size < 12 {
            return None;
        }
        let seconds = i64::from_ne_bytes(buffer[0..8].try_into().ok()?);
        let micros = i32::from_ne_bytes(buffer[8..12].try_into().ok()?);
        if seconds == 0 {
            return None;
        }
        Some(format!("{seconds}.{micros:06}"))
    }

    /// Linux: field 22 of `/proc/<pid>/stat`, the start time in clock
    /// ticks since boot. The command name (field 2) may hold spaces and
    /// parentheses, so fields are counted after its LAST `)`.
    #[cfg(not(target_os = "macos"))]
    pub fn start_time(pid: u32) -> Option<String> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let after_name = &stat[stat.rfind(')')? + 1..];
        // `after_name` starts at field 3 (state); field 22 is index 19.
        after_name.split_whitespace().nth(19).map(str::to_string)
    }

    pub fn signal(pid: u32, signal: super::SignalKind) -> io::Result<()> {
        let number = match signal {
            // SIGTERM asks; SIGKILL is the escalation a whole grace
            // period later, and nothing follows it.
            super::SignalKind::Terminate => libc::SIGTERM,
            super::SignalKind::Kill => libc::SIGKILL,
        };
        let Some(target) = pid_t(pid) else {
            // Deliberately ESRCH: a number that is no `pid_t` names no
            // process, which `classify` reads as gone.
            return Err(io::Error::from_raw_os_error(libc::ESRCH));
        };
        // SAFETY: a signal to a process this user owns; a cancelled
        // dispatch bound its own PID to the reservation.
        if unsafe { libc::kill(target, number) } == 0 {
            return Ok(());
        }
        Err(io::Error::last_os_error())
    }

    /// `kill(2)` says exactly which it was, so the process table is not
    /// consulted: `ESRCH` is gone and `EPERM` is a process that exists
    /// and belongs to somebody else.
    pub fn classify(_pid: u32, error: &io::Error) -> super::SignalFailure {
        match error.raw_os_error() {
            Some(code) if code == libc::ESRCH => super::SignalFailure::Gone,
            Some(code) if code == libc::EPERM => super::SignalFailure::NotOurs,
            _ => super::SignalFailure::Refused,
        }
    }

    pub fn uid() -> u32 {
        // SAFETY: getuid has no failure mode and touches no memory.
        unsafe { libc::getuid() }
    }

    pub type Mode = libc::mode_t;

    /// Set the process umask, answering the one it replaced.
    pub fn set_umask(mask: Mode) -> Mode {
        // SAFETY: `umask` cannot fail and touches no memory; it returns
        // the previous value, which is what the caller restores.
        unsafe { libc::umask(mask) }
    }

    pub fn out_of_descriptors(error: &io::Error) -> bool {
        matches!(
            error.raw_os_error(),
            Some(code) if code == libc::EMFILE || code == libc::ENFILE
        )
    }

    pub fn closed_terminal(error: &io::Error) -> bool {
        error.raw_os_error() == Some(libc::EIO)
    }

    pub fn stdout_is_regular_file() -> bool {
        // SAFETY: `fstat` fills a zeroed `stat` for fd 1; a failure leaves
        // it unread.
        unsafe {
            let mut st: libc::stat = std::mem::zeroed();
            libc::fstat(1, &mut st) == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFREG
        }
    }

    #[cfg(target_os = "linux")]
    pub fn peer_uid(fd: std::os::unix::io::RawFd) -> io::Result<u32> {
        // SAFETY: `getsockopt` fills a `ucred` whose size is passed in
        // and back out; the value is only read when the call succeeds.
        unsafe {
            let mut cred: libc::ucred = std::mem::zeroed();
            let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
            let rc = libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                std::ptr::addr_of_mut!(cred).cast(),
                &mut len,
            );
            if rc != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(cred.uid)
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn peer_uid(fd: std::os::unix::io::RawFd) -> io::Result<u32> {
        // SAFETY: `getpeereid` writes two uid_t this frame owns, and
        // they are only read when it succeeds.
        unsafe {
            let mut uid: libc::uid_t = 0;
            let mut gid: libc::gid_t = 0;
            if libc::getpeereid(fd, &mut uid, &mut gid) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(uid)
        }
    }

    /// A descriptor equal to `fd` that is not inherited across exec.
    fn dup_cloexec(fd: libc::c_int) -> io::Result<std::os::fd::OwnedFd> {
        use std::os::fd::FromRawFd;
        // SAFETY: `fcntl` with F_DUPFD_CLOEXEC reads no memory; the new
        // descriptor, when there is one, is owned by nothing else.
        let duplicate = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
        if duplicate < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `duplicate` is a fresh descriptor this call owns.
        Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(duplicate) })
    }

    fn make_cloexec(fd: &std::os::fd::OwnedFd) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        // SAFETY: `fcntl` with F_SETFD on a descriptor `fd` keeps open.
        if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn duplicate_onto(from: &std::os::fd::OwnedFd, onto: libc::c_int) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        // SAFETY: `dup2` replaces descriptor `onto` with a copy of `from`,
        // which `from`'s owner keeps open for the call.
        if unsafe { libc::dup2(from.as_raw_fd(), onto) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn divert_stdio() -> io::Result<super::DivertedStdio> {
        use std::os::fd::{FromRawFd, OwnedFd};
        let stdout = dup_cloexec(libc::STDOUT_FILENO)?;
        let stderr = dup_cloexec(libc::STDERR_FILENO)?;
        let mut ends: [libc::c_int; 2] = [0; 2];
        // SAFETY: `pipe` writes two descriptors into the array it is given.
        if unsafe { libc::pipe(ends.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: both descriptors were just created and nothing else
        // owns them.
        let (reader, writer) =
            unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
        make_cloexec(&reader)?;
        make_cloexec(&writer)?;
        duplicate_onto(&writer, libc::STDOUT_FILENO)?;
        duplicate_onto(&writer, libc::STDERR_FILENO)?;
        Ok(super::DivertedStdio {
            stdout: stdout.into(),
            stderr: stderr.into(),
            reader: reader.into(),
        })
    }

    pub fn restore_stdio(stdout: &std::fs::File, stderr: &std::fs::File) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        // SAFETY: `dup2` onto the standard descriptors from descriptors
        // the caller keeps open.
        let restored = unsafe {
            libc::dup2(stdout.as_raw_fd(), libc::STDOUT_FILENO) >= 0
                && libc::dup2(stderr.as_raw_fd(), libc::STDERR_FILENO) >= 0
        };
        if restored {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    /// `CLONE_NOFOLLOW` from `<sys/clonefile.h>`: clone a symlink as a link.
    #[cfg(target_os = "macos")]
    const CLONE_NOFOLLOW: u32 = 0x0001;

    #[cfg(target_os = "macos")]
    fn clonefile(src: &Path, dst: &Path) -> io::Result<()> {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let src = CString::new(src.as_os_str().as_bytes())?;
        let dst = CString::new(dst.as_os_str().as_bytes())?;
        // SAFETY: both are NUL-terminated and live across the call.
        let rc = unsafe { libc::clonefile(src.as_ptr(), dst.as_ptr(), CLONE_NOFOLLOW) };
        if rc == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    #[cfg(target_os = "macos")]
    pub fn clone_file(src: &Path, dst: &Path) -> io::Result<()> {
        clonefile(src, dst)
    }

    #[cfg(target_os = "macos")]
    pub fn clone_directory(src: &Path, dst: &Path) -> io::Result<()> {
        clonefile(src, dst)
    }

    /// `_IOW(0x94, 9, int)`: the same value on every architecture Linux
    /// ships FICLONE for that greenlift targets. `libc::Ioctl` is the request
    /// type of the target's libc (`c_ulong` on glibc, `c_int` on musl).
    #[cfg(target_os = "linux")]
    const FICLONE: libc::Ioctl = 0x4004_9409;

    #[cfg(target_os = "linux")]
    pub fn clone_file(src: &Path, dst: &Path) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        let from = std::fs::File::open(src)?;
        let to = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dst)?;
        // SAFETY: both descriptors are open for the whole call.
        let rc = unsafe { libc::ioctl(to.as_raw_fd(), FICLONE, from.as_raw_fd()) };
        if rc != 0 {
            let error = io::Error::last_os_error();
            drop(to);
            let _ = std::fs::remove_file(dst);
            return Err(error);
        }
        to.set_permissions(from.metadata()?.permissions())?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub fn clone_directory(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    pub fn clone_file(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    pub fn clone_directory(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    pub fn clone_unsupported(error: &io::Error) -> bool {
        let codes = [
            libc::EXDEV,
            libc::ENOTSUP,
            libc::EOPNOTSUPP,
            libc::ENOTTY,
            libc::EINVAL,
            libc::ENOSYS,
        ];
        error.kind() == io::ErrorKind::Unsupported
            || error
                .raw_os_error()
                .is_some_and(|code| codes.contains(&code))
    }

    pub fn try_lock_exclusive(file: &std::fs::File) -> io::Result<bool> {
        use std::os::unix::io::AsRawFd;
        // SAFETY: an advisory lock on a descriptor this process owns; the
        // kernel drops it when the descriptor closes or the process dies.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        // EWOULDBLOCK (== EAGAIN here) is the whole point: somebody holds it.
        match error.raw_os_error() {
            Some(libc::EWOULDBLOCK) => Ok(false),
            _ => Err(error),
        }
    }

    pub fn unlock(file: &std::fs::File) {
        use std::os::unix::io::AsRawFd;
        // SAFETY: releases the advisory lock on a descriptor this process
        // owns; `LOCK_UN` never blocks. It acts on the open file
        // description, so a fork-copied descriptor is released with it.
        // A failure is ignored: the close that follows drops the lock.
        let _ = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_UN) }; // close releases anyway
    }

    pub fn parent_pid() -> Option<u32> {
        // SAFETY: getppid has no failure mode and touches no memory.
        Some(unsafe { libc::getppid() } as u32)
    }

    pub fn own_process_group(command: &mut Command) {
        command.process_group(0);
    }

    pub fn own_session(mut command: Command) -> Command {
        // SAFETY: setsid is async-signal-safe and touches no memory; it is
        // the only call made between fork and exec. It fails only for a
        // process group leader, which the forked child never is.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        command
    }

    /// The negative `pid_t` that names group `pgid` for `kill(2)`, or `None`
    /// when no group has that number: 0 would be the caller's own group, and
    /// a value above `i32::MAX` wraps (negated, it would name one PROCESS).
    fn group_target(pgid: u32) -> Option<libc::pid_t> {
        pid_t(pgid).filter(|group| *group > 0).map(|group| -group)
    }

    pub fn group_alive(pgid: u32) -> bool {
        let Some(target) = group_target(pgid) else {
            return false;
        };
        // SAFETY: signal 0 performs error checking only; no signal is sent.
        // Only success counts: ESRCH is gone, and EPERM is a group that is
        // not ours (a recycled number), which is not ours to wait for.
        unsafe { libc::kill(target, 0) == 0 }
    }

    /// The process exists and this user may signal it (not `EPERM`).
    pub fn signalable(pid: u32) -> bool {
        let Some(target) = pid_t(pid) else {
            return false;
        };
        // SAFETY: signal 0 performs error checking only; no signal is sent.
        unsafe { libc::kill(target, 0) == 0 }
    }

    pub fn terminate_group(pgid: u32) -> GroupKill {
        let Some(target) = group_target(pgid) else {
            return GroupKill::NothingLeft;
        };
        // SAFETY: SIGTERM to the process group named by the negative pid
        // of a leader `own_process_group` made.
        if unsafe { libc::kill(target, libc::SIGTERM) } == 0 {
            return GroupKill::Killed;
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::ESRCH) => GroupKill::NothingLeft,
            _ => GroupKill::Refused {
                detail: error.to_string(),
            },
        }
    }

    pub fn kill_group(pgid: u32) -> GroupKill {
        let Some(target) = group_target(pgid) else {
            return GroupKill::NothingLeft;
        };
        // SAFETY: SIGKILL to a process group this process created, named
        // by the negative pid of the leader `own_process_group` made.
        if unsafe { libc::kill(target, libc::SIGKILL) } == 0 {
            return GroupKill::Killed;
        }
        let error = io::Error::last_os_error();
        // ESRCH: no member left — the ordinary outcome for a child that
        // spawned nothing and ended on its own.
        match error.raw_os_error() {
            Some(libc::ESRCH) => GroupKill::NothingLeft,
            _ => GroupKill::Refused {
                detail: format!("process group {pgid} could not be killed: {error}"),
            },
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::io;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::Command;

    use super::GroupKill;

    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER,
        ERROR_LOCK_VIOLATION, INVALID_HANDLE_VALUE, STILL_ACTIVE,
    };
    use windows_sys::Win32::Storage::FileSystem::{LockFile, UnlockFile};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, TerminateProcess, CREATE_NEW_PROCESS_GROUP,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    };

    pub fn start_time(_pid: u32) -> Option<String> {
        None
    }

    pub fn alive(pid: u32) -> bool {
        // SAFETY: a query-only handle; closed before returning.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                // A process that exists but belongs to someone else refuses
                // the handle: alive, not ours — the honest reading, as EPERM
                // is on Unix.
                return GetLastError() == ERROR_ACCESS_DENIED;
            }
            let mut code: u32 = 0;
            let ok = GetExitCodeProcess(handle, &mut code) != 0;
            CloseHandle(handle);
            ok && code == STILL_ACTIVE as u32
        }
    }

    /// Windows has one way to stop another process and it is already
    /// unblockable, so `Terminate` and `Kill` are the same call; the
    /// ladder is still walked once each, by the state machine.
    pub fn signal(pid: u32, _signal: super::SignalKind) -> io::Result<()> {
        // SAFETY: a terminate handle on a process this user owns; closed
        // on every path that opened one.
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let delivered = TerminateProcess(handle, 1);
            let error = io::Error::last_os_error();
            CloseHandle(handle);
            if delivered == 0 {
                return Err(error);
            }
            Ok(())
        }
    }

    /// Windows reports `ERROR_ACCESS_DENIED` for BOTH a process that
    /// belongs to somebody else and one that has already exited —
    /// `TerminateProcess` on an exited process is an access violation,
    /// not a no-op. The error alone therefore cannot tell the two
    /// apart, so the process table is asked: if nothing is running with
    /// that PID, the signal had nowhere to go.
    pub fn classify(pid: u32, error: &io::Error) -> super::SignalFailure {
        if !alive(pid) {
            return super::SignalFailure::Gone;
        }
        match error.raw_os_error().map(|code| code as u32) {
            // What `OpenProcess` reports for a PID that never existed.
            Some(ERROR_INVALID_PARAMETER) => super::SignalFailure::Gone,
            Some(ERROR_ACCESS_DENIED) => super::SignalFailure::NotOurs,
            _ => super::SignalFailure::Refused,
        }
    }

    pub fn clone_file(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    pub fn clone_directory(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    pub fn clone_unsupported(error: &io::Error) -> bool {
        error.kind() == io::ErrorKind::Unsupported
    }

    /// The high half of the lock's byte offset, shared by lock and unlock.
    const TOKEN_OFFSET_HIGH: u32 = 1;

    pub fn unlock(file: &std::fs::File) {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: releases the one-byte range `try_lock_exclusive` locks, on
        // a handle this process owns and that is still open. A failure
        // (the range was not locked) is ignored: the close that follows
        // drops any lock anyway.
        let handle = file.as_raw_handle() as _;
        let _ = unsafe { UnlockFile(handle, 0, TOKEN_OFFSET_HIGH, 1, 0) }; // close releases anyway
    }

    pub fn try_lock_exclusive(file: &std::fs::File) -> io::Result<bool> {
        use std::os::windows::io::AsRawHandle;
        // ONE byte, four gigabytes past anything the file will ever
        // hold. Windows byte-range locks are MANDATORY, not advisory
        // like `flock`: a lock over the file's actual content would stop
        // every other process READING the PID inside it, which is the
        // one thing that content is for. A range nothing reads is a
        // pure token, and locking past end-of-file is legal.
        // SAFETY: an exclusive byte-range lock on a handle this process
        // owns. `LockFile` never blocks — it fails immediately when the
        // range is already locked, which is `LOCK_NB` — and the lock
        // goes when the handle closes, including on process death.
        let locked = unsafe { LockFile(file.as_raw_handle() as _, 0, TOKEN_OFFSET_HIGH, 1, 0) };
        if locked != 0 {
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        // ERROR_LOCK_VIOLATION is "somebody holds it", the Windows
        // spelling of EWOULDBLOCK; anything else is a real failure.
        match error.raw_os_error() {
            Some(code) if code == ERROR_LOCK_VIOLATION as i32 => Ok(false),
            _ => Err(error),
        }
    }

    /// WSAEMFILE, and the Win32 "too many open files" a socket call can
    /// surface. Neither passes on a retry.
    pub fn out_of_descriptors(error: &io::Error) -> bool {
        matches!(error.raw_os_error(), Some(10024) | Some(4))
    }

    pub fn closed_terminal(_error: &io::Error) -> bool {
        false
    }

    pub fn stdout_is_regular_file() -> bool {
        false
    }

    pub fn parent_pid() -> Option<u32> {
        let me = std::process::id();
        // SAFETY: a process snapshot walked with the documented entry
        // size set; the handle is closed on every path.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut found = None;
            if Process32FirstW(snapshot, &mut entry) != 0 {
                loop {
                    if entry.th32ProcessID == me {
                        found = Some(entry.th32ParentProcessID);
                        break;
                    }
                    if Process32NextW(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snapshot);
            found
        }
    }

    pub fn own_process_group(command: &mut Command) {
        // A new process group so a console break aimed at us does not
        // reach the child; the tree kill below does not depend on it.
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }

    pub fn own_session(mut command: Command) -> Command {
        // Windows has no controlling terminal to leave; the check's stdin
        // is null all the same.
        own_process_group(&mut command);
        command
    }

    pub fn group_alive(pgid: u32) -> bool {
        alive(pgid)
    }

    pub fn signalable(pid: u32) -> bool {
        alive(pid)
    }

    pub fn terminate_group(pgid: u32) -> GroupKill {
        kill_group(pgid)
    }

    pub fn kill_group(pgid: u32) -> GroupKill {
        // `taskkill /T` walks the tree by parent PID and forces every
        // member, which is what a process-group SIGKILL does on Unix. A
        // job object would be tighter, but `taskkill` ships with every
        // Windows and needs no handle plumbing through `Command`.
        //
        // The documented limit: Windows re-parents a process whose parent
        // exits, so a descendant of a worker that has ALREADY ended is no
        // longer in the tree this walks and survives. The drain grace in
        // `run_with_timeout` is what bounds the wait there; the launch
        // reports its output as partial rather than hanging.
        let status = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pgid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        match status {
            Ok(status) if status.success() => GroupKill::Killed,
            // 128: "the process is not running" — nothing was left.
            Ok(status) if status.code() == Some(128) => GroupKill::NothingLeft,
            Ok(status) => GroupKill::Refused {
                detail: format!("taskkill: {status}"),
            },
            Err(e) => GroupKill::Refused {
                detail: format!("taskkill could not be launched: {e}"),
            },
        }
    }
}

/// Fill `bytes` from the operating system's random source: what makes a
/// decide nonce unguessable. Unix reads `/dev/urandom`; Windows asks
/// `BCryptGenRandom` for the system-preferred generator.
#[cfg(unix)]
pub fn os_random(bytes: &mut [u8]) -> std::io::Result<()> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")?.read_exact(bytes)
}

#[cfg(windows)]
pub fn os_random(bytes: &mut [u8]) -> std::io::Result<()> {
    use windows_sys::Win32::Security::Cryptography::{
        BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    };
    let len = u32::try_from(bytes.len())
        .map_err(|_| std::io::Error::other("too many random bytes asked for"))?;
    // SAFETY: a null algorithm handle with BCRYPT_USE_SYSTEM_PREFERRED_RNG
    // is the documented form; the buffer is valid for `len` bytes.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            len,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "BCryptGenRandom failed with NTSTATUS {status:#x}"
        )))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_ps_cpu_time_reads_in_both_the_linux_and_the_macos_form() {
        use std::time::Duration;
        assert_eq!(
            super::parse_cpu_time("00:00:07"),
            Some(Duration::from_secs(7))
        );
        assert_eq!(
            super::parse_cpu_time("1:02:03"),
            Some(Duration::from_secs(3723))
        );
        assert_eq!(
            super::parse_cpu_time("0:01.50"),
            Some(Duration::from_millis(1500))
        );
        assert_eq!(
            super::parse_cpu_time("2-00:00:01"),
            Some(Duration::from_secs(172_801))
        );
        assert_eq!(super::parse_cpu_time("junk"), None);
    }

    /// Runs `script` as a read with `$1` the lock path, raises the cancel
    /// once the script made that file, and times the run from there.
    #[cfg(unix)]
    fn cancel_read(tag: &str, script: &str) -> (super::Ended, Duration, bool) {
        let dir = crate::test_support::short_temp_dir(tag);
        let lock = dir.join("index.lock");
        let cancel = AtomicBool::new(false);
        let mut command = Command::new("sh");
        command.args(["-c", script, "sh"]).arg(&lock);
        std::thread::scope(|scope| {
            let raised = scope.spawn(|| {
                let deadline = Instant::now() + Duration::from_secs(30);
                while !lock.exists() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                cancel.store(true, Ordering::SeqCst);
                Instant::now()
            });
            let end = super::run_read_with_timeout(command, Duration::from_secs(60), &cancel)
                .expect("runs");
            let asked = raised.join().expect("raiser");
            (end.ended, asked.elapsed(), lock.exists())
        })
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_read_is_asked_to_end_and_removes_its_lock() {
        let script = "trap 'rm -f \"$1\"; exit 0' TERM; : > \"$1\"; \
                      while :; do sleep 0.05; done";
        let (ended, _, locked) = cancel_read("cancel-term", script);
        assert_eq!(ended, super::Ended::Cancelled);
        assert!(!locked, "the lock is left behind");
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_read_that_ignores_sigterm_is_killed() {
        let script = "trap '' TERM; : > \"$1\"; sleep 30";
        let (ended, took, _) = cancel_read("cancel-kill", script);
        assert_eq!(ended, super::Ended::Cancelled);
        // The grace takes 1 s; the rest is slack for a loaded host.
        assert!(took < Duration::from_secs(10), "{took:?}");
    }

    #[test]
    fn a_groups_cpu_time_is_the_sum_of_its_rows() {
        use std::time::Duration;
        let table = " 10 0:01.00\n 10 0:00.50\n 11 5:00.00\nbad line\n";
        assert_eq!(
            super::sum_group_cpu(table, 10),
            Some(Duration::from_millis(1500))
        );
        assert_eq!(super::sum_group_cpu(table, 12), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_cpu_time_of_a_busy_process_group_rises_and_a_sleeper_does_not() {
        use std::time::{Duration, Instant};
        let mut busy = std::process::Command::new("sh");
        busy.args(["-c", "while :; do :; done"]);
        super::own_process_group(&mut busy);
        let mut busy = busy.spawn().expect("spawn");
        let mut idle = std::process::Command::new("sleep");
        idle.arg("30");
        super::own_process_group(&mut idle);
        let mut idle = idle.spawn().expect("spawn");
        // `ps` reports whole seconds on some systems: sample until it shows.
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut rose = false;
        while Instant::now() < deadline {
            if super::group_cpu_time(busy.id()).is_some_and(|used| used >= Duration::from_secs(1)) {
                rose = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let sleeper = super::group_cpu_time(idle.id());
        let _ = super::kill_tree(&mut busy);
        let _ = super::kill_tree(&mut idle);
        let _ = busy.wait();
        let _ = idle.wait();
        assert!(rose, "a busy loop used at least a second of CPU");
        assert!(sleeper.is_some_and(|used| used < Duration::from_secs(1)));
    }

    #[cfg(unix)]
    #[test]
    fn a_hanging_ps_gives_no_sample_within_the_bound_and_leaves_no_child() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};
        let dir = crate::test_support::temp_dir("slow-ps");
        let pid_file = dir.join("pid");
        let script = dir.join("ps");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\n[ \"$1\" = prime ] && exit 0\necho $$ > '{}'\nexec sleep 30\n",
                pid_file.display()
            ),
        )
        .expect("write");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        crate::test_support::prime_script(&script);
        let bound = Duration::from_millis(300);
        let started = Instant::now();
        let sample = super::sample_group_cpu(&script, &[], 1, bound);
        let took = started.elapsed();
        assert_eq!(sample, None);
        assert!(took < bound + Duration::from_secs(3), "took {took:?}");
        // On a loaded host the group can be killed before the shell
        // writes its pid: then nothing of it ran on, and there is no
        // child to look for.
        if let Ok(pid) = std::fs::read_to_string(&pid_file) {
            let alive = std::process::Command::new("kill")
                .args(["-0", pid.trim()])
                .stderr(std::process::Stdio::null())
                .status()
                .expect("kill")
                .success();
            assert!(!alive, "the fake ps is gone");
        }
    }

    // A9: a persistent accept failure the loop cannot make progress on
    // has to be told from one the next accept is unaffected by, or the
    // coordinator's accept loop spins at full speed on `EMFILE` and
    // starves the handlers trying to close a descriptor.
    #[test]
    fn descriptor_exhaustion_is_told_from_a_peer_that_went_away() {
        #[cfg(unix)]
        {
            assert!(out_of_descriptors(&io::Error::from_raw_os_error(
                libc::EMFILE
            )));
            assert!(out_of_descriptors(&io::Error::from_raw_os_error(
                libc::ENFILE
            )));
            assert!(!out_of_descriptors(&io::Error::from_raw_os_error(
                libc::ECONNABORTED
            )));
            assert!(!out_of_descriptors(&io::Error::from_raw_os_error(
                libc::EINTR
            )));
        }
        assert!(!out_of_descriptors(&io::Error::from(
            io::ErrorKind::WouldBlock
        )));
    }

    use std::sync::Arc;

    use super::*;

    /// A child that prints, then outlives any test timeout, in the
    /// platform's own shell: the point is the kill, not the script.
    fn slow_child() -> Command {
        if cfg!(windows) {
            let mut command = Command::new("cmd");
            command.args([
                "/C",
                "echo start && ping -n 60 127.0.0.1 > NUL && echo done",
            ]);
            command
        } else {
            let mut command = Command::new("sh");
            command.args(["-c", "echo start; sleep 30; echo done"]);
            command
        }
    }

    #[test]
    fn run_with_timeout_kills_slow_children() {
        let command = slow_child();
        let started = Instant::now();
        let end = run_with_timeout(command, Duration::from_millis(300), None, None).expect("runs");
        assert_eq!(
            end.ended,
            Ended::TimedOut,
            "must be marked interrupted by the wall clock"
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(
            end.stdout.contains("start"),
            "output before the kill is kept: {}",
            end.stdout
        );
    }

    #[test]
    fn what_a_stop_left_running_is_a_refusal_and_a_normal_exit_asks_nothing() {
        let group_after = |mut command: Command, wall, cancel: bool| {
            command.stdout(Stdio::null());
            own_process_group(&mut command);
            let mut child = command.spawn().expect("spawns");
            let cancel = AtomicBool::new(cancel);
            let left = |_| Some("left".to_string());
            wait_then_kill(
                &mut child,
                wall,
                Some(&cancel),
                left,
                None,
                OnCancel::Kill,
                Pace::DEFAULT,
            )
            .expect("supervised")
            .0
            .group
        };
        let long = Duration::from_secs(60);
        let timed_out = group_after(slow_child(), Duration::from_millis(100), false);
        assert_eq!(timed_out.refusal(), Some("left"));
        let cancelled = group_after(slow_child(), long, true);
        assert_eq!(cancelled.refusal(), Some("left"));
        let mut quick = Command::new(std::env::current_exe().expect("this test binary"));
        quick.args(["--list"]);
        assert_eq!(group_after(quick, long, false).refusal(), None);
    }

    #[test]
    fn cancellation_kills_the_child_and_is_not_a_timeout() {
        let command = slow_child();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            flag.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let end =
            run_with_timeout(command, Duration::from_secs(30), None, Some(&cancel)).expect("runs");
        assert_eq!(
            end.ended,
            Ended::Cancelled,
            "a cancelled run has no terminal result"
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// A poll so slow that only the wake can end a wait in time.
    #[cfg(unix)]
    const SLOW: Pace = Pace {
        first_tick: Duration::from_secs(30),
        cap: Duration::from_secs(30),
    };

    #[cfg(unix)]
    fn paced(
        script: &str,
        wall: Duration,
        cancel: Option<&AtomicBool>,
        pace: Pace,
    ) -> (ProcessEnd, u32) {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        own_process_group(&mut command);
        run_prepared(command, wall, None, cancel, |_| None, OnCancel::Kill, pace).expect("runs")
    }

    /// The child exits after about 10 ms. A grandchild holds the pipes a
    /// little longer, so the child is reapable when they end: a child's own
    /// pipes close just before it can be reaped, and a check that fell in
    /// between would sleep the 30 s tick.
    #[cfg(unix)]
    #[test]
    fn the_end_of_output_wakes_the_wait_before_the_next_poll() {
        let started = Instant::now();
        let (end, _) = paced(
            "sleep 0.5 & sleep 0.01; exit 0",
            Duration::from_secs(120),
            None,
            SLOW,
        );
        assert_eq!(end.ended, Ended::Exited(0));
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "woken, not polled: {:?}",
            started.elapsed()
        );
    }

    /// 1 + 2 + 4 + 8 + 16 ms and then 20 ms a poll fits about twenty polls
    /// in 300 ms, fewer on a loaded host; a spin on the disconnected channel
    /// would make many thousands.
    #[cfg(unix)]
    #[test]
    fn a_child_that_closed_its_pipes_is_polled_without_spinning_to_the_wall() {
        let (end, polls) = paced(
            "exec >&- 2>&-; exec sleep 30",
            Duration::from_millis(300),
            None,
            Pace::DEFAULT,
        );
        assert_eq!(end.ended, Ended::TimedOut);
        assert!(polls <= 30, "{polls} polls");
    }

    #[cfg(unix)]
    #[test]
    fn a_cancel_ends_a_child_that_holds_its_pipes_open() {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            flag.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let (end, _) = paced(
            "exec sleep 30",
            Duration::from_secs(60),
            Some(&cancel),
            Pace::DEFAULT,
        );
        assert_eq!(end.ended, Ended::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// V1: a child that backgrounds something and exits leaves a
    /// descendant holding the stdout pipe. Draining it would block until
    /// THAT descendant ended — thirty seconds here, and in production
    /// past the wall clock, with the lease and the worktree still held.
    ///
    /// Unix only, because the guarantee is: a process GROUP outlives its
    /// leader and one signal reaches every member. Windows has no such
    /// thing — see the sibling test for what it can promise.
    #[cfg(unix)]
    #[test]
    fn a_backgrounded_grandchild_does_not_hold_the_launch_open() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo started; sleep 30 & exit 0"]);
        let started = Instant::now();
        let end = run_with_timeout(command, Duration::from_secs(120), None, None).expect("runs");
        assert_eq!(end.ended, Ended::Exited(0), "the child itself succeeded");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the launch returned promptly: {:?}",
            started.elapsed()
        );
        assert_eq!(
            end.group,
            GroupKill::Killed,
            "the surviving grandchild was killed, and that is recorded"
        );
        assert!(end.captured.is_complete(), "{:?}", end.captured);
        assert!(end.stdout.contains("started"), "{}", end.stdout);
    }

    /// Windows re-parents a process whose parent exits, and `taskkill /T`
    /// walks the tree by parent: a descendant of an EXITED worker is out
    /// of reach, so it can still hold the pipe. What is promised there is
    /// the bound — the drain grace ends the wait and says the output is
    /// partial, instead of the launch hanging on a process nobody can
    /// name.
    #[cfg(windows)]
    #[test]
    fn a_surviving_descendant_cannot_hold_a_windows_launch_open_forever() {
        let mut command = Command::new("cmd");
        command.args(["/C", "echo started & start /b ping -n 60 127.0.0.1 > NUL"]);
        let started = Instant::now();
        let end = run_with_timeout(command, Duration::from_secs(120), None, None).expect("runs");
        assert_eq!(end.ended, Ended::Exited(0), "the child itself succeeded");
        assert!(
            started.elapsed() < PIPE_DRAIN_GRACE * 4,
            "the drain grace bounds the wait: {:?}",
            started.elapsed()
        );
        assert!(
            started.elapsed() < Duration::from_secs(55),
            "and it does not wait for the descendant: {:?}",
            started.elapsed()
        );
    }

    /// A child that spawns nothing leaves an empty group: recorded as
    /// such, not as a failed kill.
    #[cfg(unix)]
    #[test]
    fn a_child_that_spawned_nothing_leaves_an_empty_group() {
        let mut command = Command::new("sh");
        command.args(["-c", "exit 0"]);
        let end = run_with_timeout(command, Duration::from_secs(10), None, None).expect("runs");
        assert_eq!(end.ended, Ended::Exited(0));
        assert_eq!(end.group, GroupKill::NothingLeft);
        assert!(end.group.describe().contains("nothing left"));
    }

    /// V12: the prompt is the task. A process that ends before reading it
    /// ran on something else, so the launch fails instead of reporting a
    /// completed attempt over a truncated prompt.
    #[test]
    fn a_prompt_the_process_never_read_fails_the_launch() {
        let mut command = Command::new("sh");
        // Exits at once without reading stdin; the payload is far larger
        // than any pipe buffer, so the write cannot complete.
        command.args(["-c", "exit 0"]);
        let prompt = vec![b'x'; 4 * 1024 * 1024];
        let error = run_with_timeout(command, Duration::from_secs(30), Some(prompt), None)
            .expect_err("a prompt that was not delivered is a failed launch");
        assert!(
            matches!(error, RunError::PromptWrite(_)),
            "{error}: {error:?}"
        );
    }

    /// A pipe that gives `said`, reports that on `taken`, then stays open
    /// until the sender of `open` is dropped.
    struct HeldPipe {
        said: Option<&'static [u8]>,
        taken: Sender<()>,
        open: Receiver<()>,
    }

    impl std::io::Read for HeldPipe {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            if let Some(said) = self.said.take() {
                into[..said.len()].copy_from_slice(said);
                return Ok(said.len());
            }
            // Asked again, so what was said is kept.
            let _ = self.taken.send(()); // the test may have stopped waiting
            let _ = self.open.recv(); // an error is the expected end: the holder was dropped
            Ok(0)
        }
    }

    fn held_pipe() -> (Draining, Sender<()>) {
        let (taken, was_taken) = std::sync::mpsc::channel();
        let (holder, open) = std::sync::mpsc::channel();
        let pipe = HeldPipe {
            said: Some(b"so far"),
            taken,
            open,
        };
        let draining = drain(pipe, "stdout", std::sync::mpsc::channel().0);
        was_taken
            .recv_timeout(Duration::from_secs(30))
            .expect("the pipe was read");
        (draining, holder)
    }

    #[test]
    fn a_pipe_that_ended_is_complete_even_when_the_stop_is_raised() {
        let (reading, output_ended) = std::sync::mpsc::channel();
        let draining = drain(io::Cursor::new(b"all of it"), "stdout", reading);
        // Dropped after the result is sent, so that result is there to take.
        assert_eq!(
            output_ended.recv_timeout(Duration::from_secs(30)),
            Err(RecvTimeoutError::Disconnected)
        );
        let drained = draining
            .collect(Ended::Cancelled, || true)
            .expect("collects");
        assert_eq!(drained.captured, Captured::Complete);
        assert_eq!(drained.bytes, b"all of it");
    }

    #[test]
    fn the_stop_cuts_a_held_pipe_of_a_killed_child_and_keeps_what_was_read() {
        let (draining, _holder) = held_pipe();
        let started = Instant::now();
        let drained = draining
            .collect(Ended::TimedOut, || true)
            .expect("collects");
        let took = started.elapsed();
        assert!(took < Duration::from_secs(1), "{took:?}");
        assert_eq!(drained.bytes, b"so far");
        assert_eq!(
            drained.captured,
            Captured::Partial {
                detail: "stdout was still open when a second signal ended the wait after the \
                         process group was killed; a surviving descendant may hold it"
                    .to_string()
            }
        );
    }

    #[test]
    fn the_stop_leaves_a_child_that_ended_by_itself_the_full_grace() {
        let (draining, _holder) = held_pipe();
        let started = Instant::now();
        let drained = draining
            .collect(Ended::Exited(0), || true)
            .expect("collects");
        assert!(started.elapsed() >= Duration::from_secs(5));
        assert_eq!(
            drained.captured,
            Captured::Partial {
                detail: "stdout was still open 5s after the process group was killed; \
                         a surviving descendant holds it"
                    .to_string()
            }
        );
    }

    #[test]
    fn the_stop_ends_the_wait_for_a_killed_childs_unread_stdin() {
        let (_writer, done) = std::sync::mpsc::channel();
        let started = Instant::now();
        prompt_delivered(done, Ended::Cancelled, || true).expect("the kill is the outcome");
        let took = started.elapsed();
        assert!(took < Duration::from_secs(1), "{took:?}");
    }

    /// …but a broken pipe caused by greenlift's own kill is the kill, not a
    /// prompt failure: the cancellation stays the outcome.
    #[test]
    fn a_cancelled_launch_reports_the_cancellation_not_the_broken_prompt() {
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 30"]);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            flag.store(true, Ordering::SeqCst);
        });
        let end = run_with_timeout(
            command,
            Duration::from_secs(30),
            Some(vec![b'y'; 4 * 1024 * 1024]),
            Some(&cancel),
        )
        .expect("a cancelled run is reported, not failed");
        assert_eq!(end.ended, Ended::Cancelled);
    }

    #[test]
    fn run_with_timeout_feeds_stdin_and_captures_output() {
        let mut command = Command::new("sh");
        command.args(["-c", "cat; echo processed"]);
        let end = run_with_timeout(
            command,
            Duration::from_secs(10),
            Some(b"prompt-bytes".to_vec()),
            None,
        )
        .expect("runs");
        assert_eq!(end.ended, Ended::Exited(0));
        assert!(end.stdout.contains("prompt-bytes"));
        assert!(
            end.stdout.contains("processed"),
            "{} {}",
            end.stdout,
            end.stderr
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_start_time_of_this_process_is_known_and_stable() {
        let first = start_time(std::process::id());
        assert!(first.is_some(), "no start time for the current process");
        assert_eq!(first, start_time(std::process::id()));
        assert_eq!(start_time(0), None);
        assert_eq!(start_time(u32::MAX - 7), None);
    }

    #[test]
    fn this_process_is_alive_and_a_dead_pid_is_not() {
        assert!(alive(std::process::id()));
        assert!(!alive(0));
        // A PID no live process plausibly holds on either platform.
        assert!(!alive(u32::MAX - 7));
    }

    // A PID above i32::MAX is a negative pid_t, which `kill(2)` reads as a
    // process group: it must be refused, never delivered to that group (t35).
    #[cfg(unix)]
    #[test]
    fn a_pid_that_wraps_negative_never_signals_a_process_group() {
        use std::os::unix::process::CommandExt;
        let mut victim = Command::new("sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .expect("spawn");
        let group = victim.id();
        // `-(group)` as a u32 is what an `as pid_t` cast turns back into
        // the group's negative number.
        let wrapped = group.wrapping_neg();
        let single_alive = alive(wrapped);
        let single = kill(wrapped);
        // A group number above i32::MAX wraps the other way: negated it would
        // name the process `2^32 - group`, not a group.
        let group_is_alive = group_alive(wrapped, None);
        let group_gone = kill_group(wrapped);
        let survived = victim.try_wait().expect("try_wait").is_none();
        victim.kill().expect("cleanup");
        victim.wait().expect("reap");
        assert!(!single_alive, "a wrapped PID is not a process");
        let refused = single.expect_err("a wrapped PID is no target");
        assert_eq!(refused.cause, SignalFailure::Gone);
        assert!(!group_is_alive, "a wrapped group number is no group");
        assert!(matches!(group_gone, GroupKill::NothingLeft));
        assert!(survived, "the victim's group was signalled");
    }

    #[test]
    fn the_parent_is_known() {
        let parent = parent_pid().expect("the platform names a parent");
        assert_ne!(parent, std::process::id());
    }

    // C7: the lock the kernel releases on any death, including SIGKILL.
    #[test]
    fn an_exclusive_lock_is_held_once_and_released_on_drop() {
        let dir = crate::test_support::temp_dir("lock");
        let path = dir.join("coordinator.lock");
        let mut held = LockFile::try_acquire(&path)
            .expect("acquire")
            .expect("nobody holds it");
        held.write_pid().expect("pid");
        assert!(
            LockFile::try_acquire(&path).expect("probe").is_none(),
            "a second holder is refused while the first lives"
        );
        assert_eq!(
            std::fs::read_to_string(&path).expect("read").trim(),
            std::process::id().to_string(),
            "the PID is written, as information"
        );
        drop(held);
        assert!(
            LockFile::try_acquire(&path).expect("reacquire").is_some(),
            "the lock goes with its holder, leaving the file behind"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A fork copies the descriptor, so a copy outlives the holder's close.
    /// A `dup` shares the open file description the same way: the lock must
    /// still be released at drop, with the copy open.
    #[cfg(unix)]
    #[test]
    fn drop_releases_the_lock_while_a_descriptor_copy_is_open() {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        let dir = crate::test_support::temp_dir("lock-copy");
        let path = dir.join("copy.lock");
        let held = LockFile::try_acquire(&path)
            .expect("acquire")
            .expect("nobody holds it");
        // SAFETY: `dup` of a descriptor this test owns; the new one is
        // wrapped at once, so it closes on every path.
        let copy = unsafe {
            let fd = libc::dup(held.file.as_raw_fd());
            assert!(fd >= 0, "dup");
            OwnedFd::from_raw_fd(fd)
        };
        drop(held);
        assert!(
            LockFile::try_acquire(&path).expect("reacquire").is_some(),
            "lock still held after the holder dropped: a descriptor copy kept it; `LockFile::drop` must call `imp::unlock`"
        );
        drop(copy);
        std::fs::remove_dir_all(&dir).ok(); // best-effort scratch cleanup
    }

    // C5: the escalation the coordinator reaches for one grace period
    // after a cancelled worker ignored `terminate`.
    #[test]
    fn kill_ends_a_process_that_ignores_terminate() {
        use crate::test_support::wait_until;
        let dir = crate::test_support::temp_dir("ignores-term");
        #[cfg(unix)]
        let ready = dir.join("ready");
        #[cfg(unix)]
        let mut command = {
            // SIGTERM ignored: only the hard kill ends this one. The
            // child says when the trap is installed rather than the test
            // sleeping long enough to assume it — the polite request
            // must not arrive first, or the test proves the opposite of
            // what it claims.
            let mut c = Command::new("sh");
            c.args([
                "-c",
                &format!(
                    "trap '' TERM; echo ready > '{}'; sleep 60",
                    ready.to_string_lossy()
                ),
            ]);
            c
        };
        #[cfg(windows)]
        let mut command = {
            // No trap to install: Windows has one way to stop another
            // process and it is already unblockable. So there is nothing
            // for the child to announce, and no shell either — `cmd /C`
            // re-parses the quoting `Command` applies, which is how the
            // readiness file it was told to write never appeared.
            let mut c = Command::new("ping");
            c.args(["-n", "60", "127.0.0.1"]);
            c.stdout(Stdio::null());
            c
        };
        let mut child = command.spawn().expect("spawn");
        let pid = child.id();
        // Readiness, bounded, on both: the trap on unix, the process
        // table on Windows.
        #[cfg(unix)]
        assert!(
            wait_until(std::time::Duration::from_secs(10), || ready.exists()),
            "the child never said its trap was installed"
        );
        #[cfg(windows)]
        assert!(
            wait_until(std::time::Duration::from_secs(10), || alive(pid)),
            "the child never reached the process table"
        );
        terminate(pid).expect("the polite request is delivered");
        // The property is that NOTHING happened: sampled across a
        // window, not read once at an arbitrary moment.
        #[cfg(unix)]
        assert!(
            crate::test_support::stays(std::time::Duration::from_millis(300), || alive(pid)),
            "the worker ignored the polite request"
        );
        match kill(pid) {
            Ok(()) => {}
            // Windows has one way to stop another process and it is
            // already unblockable: the polite request ended it, so the
            // escalation finds nothing left to deliver to. That is a
            // delivery failure that must NOT be retried, which is the
            // property under test here.
            Err(e) => {
                let unblockable_terminate = cfg!(windows);
                assert!(
                    unblockable_terminate,
                    "the escalation was not delivered: {e}"
                );
                assert_eq!(e.cause, SignalFailure::Gone, "{e}");
                assert!(!e.could_pass(), "{e}");
            }
        }
        let _ = child.wait();
        assert!(
            wait_until(std::time::Duration::from_secs(10), || !alive(pid)),
            "the hard kill ends it"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 0 (this process's own group) and 1 (`kill(-1)`: every process this
    /// user owns) are never a group greenlift made; nothing is signalled.
    #[test]
    fn the_own_group_and_every_process_are_never_killed_as_a_group() {
        assert_eq!(kill_group(0), GroupKill::NothingLeft);
        assert_eq!(kill_group(1), GroupKill::NothingLeft);
    }

    // A7: the delivery was discarded, so the coordinator recorded a
    // cancellation it had never sent. What the OS refused, and whether
    // trying again could ever work, is the whole answer.
    #[test]
    fn a_signal_the_os_refuses_says_which_refusal_it_was() {
        // Nothing is bound to the lease: PID 0 is "this process group"
        // on Unix, and never a worker.
        let unbound = terminate(0).expect_err("pid 0 is not a target");
        assert_eq!(unbound.cause, SignalFailure::Gone);
        assert_eq!(unbound.signal, SignalKind::Terminate);
        assert!(!unbound.could_pass(), "there is nothing to deliver to");

        // A PID no live process plausibly holds: gone, and no escalation
        // ladder is worth walking for it.
        let gone = kill(u32::MAX - 7).expect_err("no such process");
        assert_eq!(gone.cause, SignalFailure::Gone);
        assert_eq!(gone.signal, SignalKind::Kill);
        assert!(!gone.could_pass());
        assert!(gone.to_string().contains("no such process"), "{gone}");

        // A live process this user does not own: `alive` says yes (it is
        // conservative), and the signal says the PID was recycled — so
        // the ladder stops rather than signalling a stranger for ever.
        #[cfg(unix)]
        {
            // PID 1 is init/launchd: alive, and not ours.
            assert!(alive(1), "init is alive");
            // Skip it when PID 1 is ours: a container's init (tini in a gate
            // pod) runs as the same user, and the SIGTERM below would shut
            // the container down with the test run inside it (t35).
            let init_is_ours = {
                use std::os::unix::fs::MetadataExt;
                std::fs::metadata("/proc/1").is_ok_and(|m| m.uid() == uid())
            };
            if uid() != 0 && !init_is_ours {
                let stranger = terminate(1).expect_err("not ours");
                assert_eq!(stranger.cause, SignalFailure::NotOurs);
                assert!(
                    !stranger.could_pass(),
                    "retrying means signalling somebody else's process"
                );
                assert!(stranger.to_string().contains("recycled"), "{stranger}");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_uid_we_serve_is_the_one_we_run_as() {
        let me = uid();
        let (here, there) = std::os::unix::net::UnixStream::pair().expect("socketpair");
        assert_eq!(peer_uid(&here).expect("peer"), me);
        assert_eq!(peer_uid(&there).expect("peer"), me);
    }

    #[test]
    fn kill_tree_ends_a_child_and_its_grandchild() {
        let mut command = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", "ping -n 60 127.0.0.1 > NUL"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "sleep 60 & sleep 60"]);
            c
        };
        own_process_group(&mut command);
        let mut child = command.spawn().expect("spawn");
        let pid = child.id();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(alive(pid));
        kill_tree(&mut child).expect("kill");
        let status = child.wait().expect("wait");
        assert!(!status.success());
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!alive(pid));
    }
}

pub mod interrupt {
    //! A command that must finish its current step before it stops: after
    //! [`defer`], `SIGINT` and `SIGTERM` only record themselves, and the caller
    //! asks [`pending`] between steps. A caught signal is reset to its default in
    //! a spawned child, so nothing it starts inherits the deferral.

    use std::io;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

    /// Raised with [`RECORDED`]: what [`super::run_with_timeout`] watches.
    static ASKED: AtomicBool = AtomicBool::new(false);
    /// The signal number last recorded; 0 is none.
    static RECORDED: AtomicI32 = AtomicI32::new(0);
    /// How many `SIGINT` and `SIGTERM` [`defer`]'s handlers recorded since it
    /// was called.
    static COUNT: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    /// How many [`reading`] guards are alive: a second signal is then only
    /// recorded, and does not end this process.
    static READS: AtomicU32 = AtomicU32::new(0);

    /// Which signal asked the command to stop.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Interrupt {
        /// `SIGINT`: Ctrl-C.
        Int,
        /// `SIGTERM`: a supervisor's stop.
        Term,
    }

    /// Records `SIGINT` and `SIGTERM` from now on instead of dying of them. A
    /// second signal of the same kind kills this process as usual unless a
    /// [`reading`] guard is alive: then it is only recorded, and the guard's
    /// holder ends its child (at once on [`second_asked`], or already on
    /// [`flag`]), so a child step in its own process group, which a signal does
    /// not reach, never outlives it. A signal the process inherited as ignored
    /// stays ignored. Calling it again does nothing. On a platform without
    /// signals it does nothing, and [`pending`] stays `None`.
    pub fn defer() -> io::Result<()> {
        imp::defer()
    }

    /// Gives both signals their usual effect again after [`defer`], unless
    /// one is already pending. The caller reads [`pending`] after it: a
    /// signal may come just before.
    pub fn stop_deferring() -> io::Result<()> {
        if pending().is_some() {
            return Ok(());
        }
        imp::restore()
    }

    /// Raised once a deferred signal came: pass it as the `cancel` of a child
    /// that must not outlive the command.
    pub fn flag() -> &'static AtomicBool {
        &ASKED
    }

    /// Whether a second signal of the same kind came since [`defer`]: the holder
    /// of a [`reading`] guard then stops waiting, and kills its child if one
    /// still runs. The runner also stops waiting for the pipes of a child it
    /// killed.
    pub fn second_asked() -> bool {
        COUNT.iter().any(|seen| seen.load(Ordering::SeqCst) >= 2)
    }

    /// Held while a read, a git of a programme load, a
    /// [`super::run_interruptible`] run, or reap's `programme launches` probe
    /// supervises a child, and while `stranded`'s board fetch, `reap`'s fetch or
    /// `stranded`'s base fetch and its lock sweep run: a second signal then
    /// does not kill this process,
    /// which must first kill the child (the whole group of a read or of such a
    /// run, a load fetch's git alone, the probe's session). That signal also
    /// ends the runner's wait for the pipes of a child it killed.
    #[must_use]
    pub fn reading() -> Reading {
        READS.fetch_add(1, Ordering::SeqCst);
        Reading(())
    }

    /// The guard of [`reading`].
    pub struct Reading(());

    impl Drop for Reading {
        fn drop(&mut self) {
            READS.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// The signal of that number, when it is one [`defer`] records.
    pub fn from_number(signal: i32) -> Option<Interrupt> {
        imp::read(signal)
    }

    /// The signal received since [`defer`], if one was.
    pub fn pending() -> Option<Interrupt> {
        imp::read(RECORDED.load(Ordering::SeqCst))
    }

    #[cfg(unix)]
    mod imp {
        use super::{Interrupt, Ordering, ASKED, COUNT, READS, RECORDED};
        use std::io;
        use std::sync::atomic::AtomicBool;

        /// Set once the handlers are installed: a second `defer` must not
        /// install the handlers again.
        static DEFERRED: AtomicBool = AtomicBool::new(false);

        extern "C" fn record(signal: libc::c_int) {
            let slot = usize::from(signal == libc::SIGTERM);
            let before = COUNT[slot].fetch_add(1, Ordering::SeqCst);
            RECORDED.store(signal, Ordering::SeqCst);
            ASKED.store(true, Ordering::SeqCst);
            if before >= 1 && READS.load(Ordering::SeqCst) == 0 {
                // SAFETY: `signal` and `raise` are async-signal-safe; the
                // default action ends the process as it would have.
                unsafe {
                    libc::signal(signal, libc::SIG_DFL);
                    libc::raise(signal);
                }
            }
        }

        pub(super) fn defer() -> io::Result<()> {
            if DEFERRED.load(Ordering::SeqCst) {
                return Ok(());
            }
            // Before the handlers exist, so no signal's count is lost.
            for seen in &COUNT {
                seen.store(0, Ordering::SeqCst);
            }
            for signal in [libc::SIGINT, libc::SIGTERM] {
                // SAFETY: a zeroed sigaction is a valid starting value; the
                // handler only touches atomics, and `signal` and `raise`, which are
                // async-signal-safe.
                // `previous` is read only after `sigaction` filled it.
                unsafe {
                    let mut previous: libc::sigaction = std::mem::zeroed();
                    if libc::sigaction(signal, std::ptr::null(), &mut previous) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    // An inherited ignore stays: it is never replaced, not
                    // even for an instant.
                    if previous.sa_sigaction == libc::SIG_IGN {
                        continue;
                    }
                    let mut action: libc::sigaction = std::mem::zeroed();
                    action.sa_sigaction =
                        record as extern "C" fn(libc::c_int) as libc::sighandler_t;
                    action.sa_flags = libc::SA_RESTART;
                    if libc::sigemptyset(&mut action.sa_mask) != 0
                        || libc::sigaction(signal, &action, std::ptr::null_mut()) != 0
                    {
                        return Err(io::Error::last_os_error());
                    }
                }
            }
            DEFERRED.store(true, Ordering::SeqCst);
            Ok(())
        }

        pub(super) fn restore() -> io::Result<()> {
            if !DEFERRED.swap(false, Ordering::SeqCst) {
                return Ok(());
            }
            for signal in [libc::SIGINT, libc::SIGTERM] {
                // SAFETY: a zeroed sigaction is a valid starting value, and
                // `current` is read only after `sigaction` filled it.
                unsafe {
                    let mut current: libc::sigaction = std::mem::zeroed();
                    if libc::sigaction(signal, std::ptr::null(), &mut current) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if current.sa_sigaction == libc::SIG_IGN {
                        continue; // inherited: `defer` left it too
                    }
                    if libc::signal(signal, libc::SIG_DFL) == libc::SIG_ERR {
                        return Err(io::Error::last_os_error());
                    }
                }
            }
            Ok(())
        }

        pub(super) fn read(signal: i32) -> Option<Interrupt> {
            match signal {
                libc::SIGINT => Some(Interrupt::Int),
                libc::SIGTERM => Some(Interrupt::Term),
                _ => None,
            }
        }
    }

    #[cfg(not(unix))]
    mod imp {
        use super::Interrupt;
        use std::io;

        pub(super) fn defer() -> io::Result<()> {
            Ok(())
        }

        pub(super) fn restore() -> io::Result<()> {
            Ok(())
        }

        pub(super) fn read(_signal: i32) -> Option<Interrupt> {
            None
        }
    }

    #[cfg(all(test, unix))]
    mod tests {
        use super::*;

        #[test]
        fn a_deferred_sigterm_is_recorded_not_fatal() {
            defer().expect("handlers install");
            assert_eq!(pending(), None);
            // SAFETY: raising a signal this process now handles.
            assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
            assert_eq!(pending(), Some(Interrupt::Term));
            assert!(flag().load(Ordering::SeqCst));
        }
    }

    #[test]
    fn the_5m_sample_is_index_one_and_needs_two_samples() {
        use super::sample_5m;
        assert_eq!(sample_5m(&[1.0, 2.5, 3.0], 3), Some(2.5));
        assert_eq!(sample_5m(&[1.0, 2.5, 0.0], 2), Some(2.5));
        assert_eq!(sample_5m(&[1.0, 2.5, 0.0], 1), None);
        assert_eq!(sample_5m(&[1.0, 2.5, 0.0], -1), None);
        assert_eq!(sample_5m(&[1.0, f64::NAN, 0.0], 3), None);
        assert_eq!(sample_5m(&[1.0, -0.5, 0.0], 3), None);
    }
}

#[cfg(unix)]
pub mod terminal {
    //! The controlling terminal of a full-screen view (`greenlift programme
    //! graph`): its saved settings and raw mode, its size, waiting on its
    //! input, writes to it and the signals that stop the view. Standard
    //! input and output are the terminal. Every system call is one small
    //! wrapper here, so the view itself names no platform API.

    use std::io;

    const STDIN: libc::c_int = 0;
    const STDOUT: libc::c_int = 1;

    /// `SIGINT`, `SIGTERM` and `SIGHUP`: the signals that stop a view.
    pub const SIGINT: i32 = libc::SIGINT;
    pub const SIGTERM: i32 = libc::SIGTERM;
    pub const SIGHUP: i32 = libc::SIGHUP;

    /// The terminal's settings as they were before the view changed them.
    #[derive(Clone, Copy)]
    pub struct Settings(libc::termios);

    /// The terminal's current settings.
    pub fn settings() -> io::Result<Settings> {
        // SAFETY: a zeroed termios is a valid out-parameter; `tcgetattr` fills
        // it and it is read only when the call succeeded.
        unsafe {
            let mut state: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(STDIN, &mut state) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Settings(state))
        }
    }

    fn set(state: &libc::termios, when: libc::c_int) -> io::Result<()> {
        // SAFETY: `state` is a valid termios borrowed for the call.
        if unsafe { libc::tcsetattr(STDIN, when, state) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Raw mode from `saved`: one byte per read, no echo, no signal keys
    /// (Ctrl-C arrives as the byte `0x03`). Pending input is dropped.
    pub fn enter_raw(saved: &Settings) -> io::Result<()> {
        let mut raw = saved.0;
        // SAFETY: `raw` is a valid termios; `cfmakeraw` only edits it.
        unsafe { libc::cfmakeraw(&mut raw) };
        raw.c_cc[libc::VMIN] = 1;
        raw.c_cc[libc::VTIME] = 0;
        set(&raw, libc::TCSAFLUSH)
    }

    /// Puts `saved` back at once. Not `TCSAFLUSH` or `TCSADRAIN`: both first
    /// wait for the output to be read, which never happens on a terminal
    /// nobody reads, and the caller would never exit. Unread input is
    /// dropped as `TCSAFLUSH` would. A BSD kernel marks the switch back to
    /// canonical mode `PENDIN`, which its next read clears. A closed terminal
    /// refuses both calls, and then there is nothing to restore.
    pub fn restore(saved: &Settings) {
        // SAFETY: a flush of the input queue of a descriptor this process holds.
        let _ = unsafe { libc::tcflush(STDIN, libc::TCIFLUSH) }; // a closed terminal refuses it; nothing is left to flush
        let _ = set(&saved.0, libc::TCSANOW); // a closed terminal refuses it; nothing is left to restore
    }

    /// One `write(2)` of `bytes`, never retried: on a terminal nobody reads
    /// it blocks until a signal interrupts it, and the caller goes on. What
    /// was written, if anything, is not reported.
    pub fn write_once(bytes: &[u8]) {
        let (start, len) = (bytes.as_ptr().cast(), bytes.len());
        // SAFETY: `start` and `len` are those of the live slice `bytes`.
        let _ = unsafe { libc::write(STDOUT, start, len) }; // best effort: the caller goes on
    }

    /// Writes all of `bytes`. An interrupted write is retried unless
    /// `stopping` says a stop was asked for, so a signal ends a write that
    /// blocks on a terminal nobody reads.
    pub fn write_all(bytes: &[u8], stopping: &dyn Fn() -> bool) -> io::Result<()> {
        let mut rest = bytes;
        while !rest.is_empty() {
            // SAFETY: `rest` is a live slice and the length passed is its own.
            let written = unsafe { libc::write(STDOUT, rest.as_ptr().cast(), rest.len()) };
            let Ok(written) = usize::try_from(written) else {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted && !stopping() {
                    continue;
                }
                return Err(error);
            };
            rest = &rest[written.min(rest.len())..];
        }
        Ok(())
    }

    /// What waiting on the terminal's input found.
    #[derive(Debug, PartialEq, Eq)]
    pub enum Input {
        /// Nothing before the timeout.
        Idle,
        Bytes(Vec<u8>),
        /// End of input, a hangup or an error on the terminal.
        Ended,
        /// A signal arrived while waiting.
        Interrupted,
    }

    fn failed_read() -> Input {
        if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            Input::Interrupted
        } else {
            Input::Ended
        }
    }

    /// Waits up to `timeout_ms` for input and reads what is there. A timeout
    /// is idle, never the end of input.
    pub fn wait_input(timeout_ms: i32) -> Input {
        let mut watch = libc::pollfd {
            fd: STDIN,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd and a count of one.
        let ready = unsafe { libc::poll(&mut watch, 1, timeout_ms) };
        if ready < 0 {
            return failed_read();
        }
        if ready == 0 {
            return Input::Idle;
        }
        if watch.revents & libc::POLLIN == 0 {
            return Input::Ended; // POLLHUP, POLLERR or POLLNVAL with nothing to read
        }
        let mut buffer = [0u8; 256];
        // SAFETY: the buffer is live for the call and its length is passed.
        let count = unsafe { libc::read(STDIN, buffer.as_mut_ptr().cast(), buffer.len()) };
        match usize::try_from(count) {
            Ok(0) => Input::Ended,
            Ok(read) => Input::Bytes(buffer[..read].to_vec()),
            Err(_) => failed_read(),
        }
    }

    /// The terminal's size as columns and rows, when it has one.
    pub fn size() -> Option<(usize, usize)> {
        // SAFETY: a zeroed winsize is a valid out-parameter for TIOCGWINSZ,
        // read only when the call succeeded.
        unsafe {
            let mut size: libc::winsize = std::mem::zeroed();
            (libc::ioctl(STDOUT, libc::TIOCGWINSZ, &mut size) == 0
                && size.ws_col > 0
                && size.ws_row > 0)
                .then_some((usize::from(size.ws_col), usize::from(size.ws_row)))
        }
    }

    /// Calls `handler` with the signal's number on `SIGINT`, `SIGTERM` and
    /// `SIGHUP`. The handler must only store an atomic. No `SA_RESTART`: a
    /// signal interrupts the caller's wait and writes, so it sees the stop.
    pub fn on_stop_signals(handler: extern "C" fn(i32)) -> io::Result<()> {
        for number in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // SAFETY: a zeroed sigaction is a valid starting value; the
            // handler is the caller's async-signal-safe function.
            let failed = unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = handler as libc::sighandler_t;
                action.sa_flags = 0;
                libc::sigemptyset(&mut action.sa_mask) != 0
                    || libc::sigaction(number, &action, std::ptr::null_mut()) != 0
            };
            if failed {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}
