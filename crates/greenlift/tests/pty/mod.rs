//! The pseudo-terminal harness shared by the tests that type Ctrl-C at a
//! greenlift whose `git` is stuck.

use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// The master of a pseudo-terminal, and everything read from it.
pub struct Transcript {
    master: std::fs::File,
    read: Vec<u8>,
}

impl Transcript {
    pub fn new(master: std::os::fd::OwnedFd) -> Self {
        use std::os::fd::AsRawFd;
        // SAFETY: flag changes on a descriptor this value owns.
        unsafe {
            assert_ne!(
                libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC),
                -1
            );
            let flags = libc::fcntl(master.as_raw_fd(), libc::F_GETFL);
            assert_ne!(flags, -1);
            assert_ne!(
                libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK),
                -1
            );
        }
        Self {
            master: master.into(),
            read: Vec::new(),
        }
    }

    /// Reads what is there now, then returns all that was ever read.
    pub fn drain(&mut self) -> String {
        use std::io::{ErrorKind, Read};
        let mut buffer = [0u8; 4096];
        loop {
            match self.master.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => self.read.extend_from_slice(&buffer[..count]),
                // Nothing there now, or (EIO, Linux) the slave is closed.
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
                        || error.raw_os_error() == Some(libc::EIO) =>
                {
                    break
                }
                Err(error) => panic!("read of the terminal: {error}"),
            }
        }
        String::from_utf8_lossy(&self.read).into_owned()
    }

    /// Drains until `done` answers, or panics with the transcript.
    pub fn wait_for(&mut self, what: &str, limit: Duration, mut done: impl FnMut(&str) -> bool) {
        let deadline = Instant::now() + limit;
        loop {
            let seen = self.drain();
            if done(&seen) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "no {what} after {limit:?}: {seen:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn type_byte(&mut self, byte: u8) {
        use std::io::Write;
        if let Err(error) = self.master.write_all(&[byte]) {
            panic!("typed {byte:#x}: {error}: {:?}", self.drain());
        }
    }
}

/// Kills the group a session leader leads when the test fails, so that no
/// `git`, `ssh` or `sleep` of it is left.
pub struct GroupOnFailure(pub i32);

impl Drop for GroupOnFailure {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // SAFETY: `kill` takes plain integers and touches no memory.
            unsafe { libc::kill(-self.0, libc::SIGKILL) };
        }
    }
}

/// A `git` whose command matching `$FAKE_STUCK` writes its pid to `hung` and
/// stays, at most 60 s. It ignores SIGINT, and SIGHUP, which greenlift, its
/// session's leader, may bring on the group by exiting; it answers a SIGTERM
/// only with the marker `asked`. So only a SIGKILL ends it.
pub const STUCK_GIT: &str = r#"case "$*" in
  $FAKE_STUCK)
    if mkdir "$FAKE_DIR/taken" 2>/dev/null; then
      trap '' HUP INT
      trap ': > "$FAKE_DIR/asked"' TERM
      echo $$ > "$FAKE_DIR/hung"
      tries=0
      while [ -d "$FAKE_DIR" ] && [ "$tries" -lt 600 ]; do
        tries=$((tries + 1))
        sleep 0.1
      done
      exit 1
    fi ;;
esac
exec "$REAL_GIT" "$@"
"#;

/// Kills the stuck `git` when dropped, so a failed test leaves none behind.
pub struct StuckGit(pub i32);

impl Drop for StuckGit {
    fn drop(&mut self) {
        if alive(self.0) {
            // SAFETY: `kill` takes plain integers and touches no memory.
            unsafe { libc::kill(self.0, libc::SIGKILL) };
        }
    }
}

/// Whether a process `pid`, or a member of the group it leads, still runs.
pub fn alive(pid: i32) -> bool {
    // SAFETY: `kill` with signal 0 takes plain integers, touches no memory
    // and sends nothing.
    unsafe { libc::kill(pid, 0) == 0 || libc::kill(-pid, 0) == 0 }
}

/// Kills and reaps greenlift when dropped.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill(); // already exited: nothing to stop
        let _ = self.0.wait(); // already reaped: nothing to wait for
    }
}

/// Runs `command` on a terminal of its own, waits until its stuck `git` has
/// written its pid to `out/hung`, types a Ctrl-C and then, once `between`
/// returns, a second one. Greenlift must end and leave that `git` dead. Gives
/// how it ended, how long that took from the second Ctrl-C, and what the
/// terminal showed. The caller sets the command's stdout.
pub fn second_ctrl_c(
    mut command: Command,
    out: &Path,
    between: impl FnOnce(&mut Transcript, &Path),
) -> (ExitStatus, Duration, String) {
    use std::os::unix::process::CommandExt;
    let (master, slave) = greenlift_core::procs::open_test_pty();
    let mut terminal = Transcript::new(master);
    command
        .stdin(Stdio::from(slave.try_clone().expect("dup")))
        .stderr(Stdio::from(slave));
    // SAFETY: `signal` is async-signal-safe.
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            Ok(())
        });
    }
    let mut command = greenlift_core::procs::take_terminal_on_spawn(command);
    let mut greenlift = Running(command.spawn().expect("greenlift runs"));
    // Declared after `greenlift`, so dropped before it: the group is killed
    // before `Running` kills and reaps the leader.
    let _group = GroupOnFailure(i32::try_from(greenlift.0.id()).expect("pid"));
    drop(command); // the test's ends of the slave

    let mut git_pid = None;
    terminal.wait_for("hung git", Duration::from_secs(60), |_| {
        git_pid = std::fs::read_to_string(out.join("hung"))
            .ok()
            .and_then(|pid| pid.strip_suffix('\n')?.parse::<i32>().ok());
        git_pid.is_some()
    });
    let git_pid = git_pid.expect("waited for");
    let _git = StuckGit(git_pid);
    // Past the first polls of the wait, so it is at its slowest pace.
    std::thread::sleep(Duration::from_millis(200));

    terminal.type_byte(0x03);
    between(&mut terminal, out);
    terminal.type_byte(0x03);
    let repeated = Instant::now();

    let mut status = None;
    terminal.wait_for("exit of greenlift", Duration::from_secs(10), |_| {
        status = greenlift.0.try_wait().expect("wait");
        status.is_some()
    });
    let status = status.expect("waited for");
    let took = repeated.elapsed();
    let seen = terminal.drain();
    terminal.wait_for("end of the git", Duration::from_secs(5), |_| {
        !alive(git_pid)
    });
    (status, took, seen)
}
