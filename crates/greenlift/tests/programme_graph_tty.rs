//! `greenlift programme graph` full-screen mode on a real pseudo-terminal: it
//! stays alive while idle, `q` and SIGTERM put the termios settings back,
//! a hangup ends it at once with no process left, and a plain end of input
//! exits 0. Every run pins the state and config directories to scratch values.
#![cfg(unix)]

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");
const MAP: &str = "# Demo\n\n## Destination\n\nShip it.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\nNone.\n\n## Not yet specified\n\nNone.\n\n## Out of scope\n\nNone.\n";
const TICKET: &str = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = []\n+++\n# Chart the map\n\n## Question\n\nWhich?\n";

fn git(dir: &Path, args: &[&str]) {
    let out = git_command(dir)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?}");
}

struct World {
    _scratch: TempDir,
    root: PathBuf,
}

impl World {
    fn new() -> Self {
        let scratch = short_temp_dir("graph-tty");
        let root = scratch.to_path_buf();
        for sub in ["state", "config"] {
            std::fs::create_dir_all(root.join(sub)).expect("scratch dir");
        }
        let repo = root.join("alpha");
        let dir = repo.join("docs/programmes/p");
        std::fs::create_dir_all(&dir).expect("programme dir");
        git(&repo, &["init", "-q"]);
        std::fs::write(dir.join("map.md"), MAP).expect("map");
        std::fs::write(dir.join("t01.md"), TICKET).expect("ticket");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        Self {
            _scratch: scratch,
            root,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_")
                || name.starts_with("CLAUDE")
                || name == "COLUMNS"
                || name == "LINES"
                || name == "NO_COLOR"
                || name == "LC_ALL"
                || name == "LC_CTYPE"
            {
                command.env_remove(&key);
            }
        }
        command
            .env("GREENLIFT_HERDR", "off")
            .env("GREENLIFT_STATE_DIR", self.root.join("state"))
            .env("GREENLIFT_CONFIG_DIR", self.root.join("config"))
            .env("LANG", "en_US.UTF-8")
            .env("TERM", "xterm-256color")
            .args(["programme", "graph"])
            .arg(self.root.join("alpha/docs/programmes/p"))
            .arg("--no-fetch");
        command
    }
}

struct Pty {
    master: OwnedFd,
    slave: OwnedFd,
}

fn open_pty() -> Pty {
    let (mut master, mut slave) = (0, 0);
    let size = libc::winsize {
        ws_row: 24,
        ws_col: 100,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: valid out-pointers for both descriptors; the name, termios
    // and window-size arguments are null on every platform's signature.
    let rc = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(rc, 0, "openpty");
    // SAFETY: openpty returned two fresh descriptors this test now owns.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    // SAFETY: a window size set and a flag change on a descriptor this test
    // owns; `size` is live for the ioctl.
    unsafe {
        assert_eq!(libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ, &size), 0);
        for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
            // Parallel tests fork: a leaked end would keep a hangup from happening.
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        let flags = libc::fcntl(master.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    Pty { master, slave }
}

fn termios_of(fd: &OwnedFd) -> libc::termios {
    // SAFETY: a zeroed termios is a valid out-parameter for tcgetattr.
    unsafe {
        let mut state: libc::termios = std::mem::zeroed();
        assert_eq!(libc::tcgetattr(fd.as_raw_fd(), &mut state), 0);
        state
    }
}

/// Whether two settings are the same, `PENDIN` aside: a BSD kernel sets that
/// flag itself when a terminal goes back to canonical mode without TCSAFLUSH
/// (which the viewer avoids: it waits for the output to be read), and clears
/// it at the next read.
fn same_settings(a: &libc::termios, b: &libc::termios) -> bool {
    let lflag = |t: &libc::termios| t.c_lflag & !libc::PENDIN;
    a.c_iflag == b.c_iflag
        && a.c_oflag == b.c_oflag
        && a.c_cflag == b.c_cflag
        && lflag(a) == lflag(b)
        && a.c_cc == b.c_cc
}

/// What the child wrote since the last call.
fn drain(master: &OwnedFd) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        // SAFETY: the buffer is live and its length is passed.
        let count =
            unsafe { libc::read(master.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len()) };
        match usize::try_from(count) {
            Ok(read) if read > 0 => out.extend_from_slice(&buffer[..read]),
            _ => return out,
        }
    }
}

fn spawn(world: &World, tty: &Pty) -> Child {
    let mut command = world.command();
    let dup = |fd: &OwnedFd| Stdio::from(fd.try_clone().expect("dup"));
    command
        .stdin(dup(&tty.slave))
        .stdout(dup(&tty.slave))
        .stderr(dup(&tty.slave));
    // No controlling terminal: when its session leader exits, macOS revokes
    // the terminal and the termios comparison would have nothing to read.
    command.spawn().expect("greenlift starts")
}

/// Reads the terminal until `needle` shows; returns every byte read.
fn wait_for_output(master: &OwnedFd, needle: &str) -> Vec<u8> {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        seen.extend(drain(master));
        if String::from_utf8_lossy(&seen).contains(needle) {
            return seen;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("no {needle:?} in {:?}", String::from_utf8_lossy(&seen));
}

fn wait_exit(child: &mut Child, master: &OwnedFd, within: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        drain(master);
        if let Some(status) = child.try_wait().expect("try_wait") {
            return status;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().expect("a stuck viewer is killed");
    panic!("the viewer did not exit within {within:?}");
}

fn write_master(master: &OwnedFd, bytes: &[u8]) {
    // SAFETY: the slice is live and its length is passed.
    let written = unsafe { libc::write(master.as_raw_fd(), bytes.as_ptr().cast(), bytes.len()) };
    assert_eq!(usize::try_from(written).ok(), Some(bytes.len()));
}

#[test]
fn idle_for_five_seconds_it_lives_and_q_quits_with_the_terminal_restored() {
    let world = World::new();
    let tty = open_pty();
    let before = termios_of(&tty.slave);
    let mut child = spawn(&world, &tty);
    wait_for_output(&tty.master, "ready");
    assert!(
        !same_settings(&before, &termios_of(&tty.slave)),
        "raw mode while it runs"
    );

    let idle_until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < idle_until {
        drain(&tty.master);
        assert!(
            child.try_wait().expect("try_wait").is_none(),
            "alive while idle"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    write_master(&tty.master, b"q");
    let status = wait_exit(&mut child, &tty.master, Duration::from_secs(5));
    assert_eq!(status.code(), Some(0));
    assert!(same_settings(&before, &termios_of(&tty.slave)));
}

#[test]
fn ctrl_c_restores_the_terminal_and_exits_130_where_q_exits_0() {
    for (key, code) in [(0x03u8, 130), (b'q', 0)] {
        let world = World::new();
        let tty = open_pty();
        let before = termios_of(&tty.slave);
        let mut child = spawn(&world, &tty);
        wait_for_output(&tty.master, "ready");
        assert!(!same_settings(&before, &termios_of(&tty.slave)), "raw mode");
        write_master(&tty.master, &[key]);
        let status = wait_exit(&mut child, &tty.master, Duration::from_secs(5));
        assert_eq!(status.code(), Some(code), "key {key:#x}");
        assert!(
            same_settings(&before, &termios_of(&tty.slave)),
            "key {key:#x}"
        );
    }
}

#[test]
fn it_exits_even_when_nobody_reads_its_terminal_any_more() {
    // Regression: the settings were restored with TCSAFLUSH, which waits for
    // the output to be read first; with no reader the viewer never exited,
    // through SIGTERM too.
    let world = World::new();
    let tty = open_pty();
    let mut child = spawn(&world, &tty);
    wait_for_output(&tty.master, "ready");
    write_master(&tty.master, b"q");
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut status = None;
    while Instant::now() < deadline && status.is_none() {
        status = child.try_wait().expect("try_wait"); // no drain: nobody reads
        std::thread::sleep(Duration::from_millis(20));
    }
    let Some(status) = status else {
        child.kill().expect("a stuck viewer is killed");
        child.wait().expect("reaped");
        panic!("the viewer did not exit with its output unread");
    };
    assert_eq!(status.code(), Some(0));
}

#[test]
fn sigterm_restores_the_terminal_and_exits_128_plus_15() {
    let world = World::new();
    let tty = open_pty();
    let before = termios_of(&tty.slave);
    let mut child = spawn(&world, &tty);
    wait_for_output(&tty.master, "ready");
    let pid = i32::try_from(child.id()).expect("pid");
    // SAFETY: signals the child this test spawned and still owns.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
    let status = wait_exit(&mut child, &tty.master, Duration::from_secs(5));
    assert_eq!(status.code(), Some(128 + 15));
    assert!(same_settings(&before, &termios_of(&tty.slave)));
}

#[test]
fn closing_the_terminal_ends_the_viewer_within_a_second() {
    let world = World::new();
    let tty = open_pty();
    let mut child = spawn(&world, &tty);
    wait_for_output(&tty.master, "ready");
    let Pty { master, slave } = tty;
    drop(slave);
    let pid = i32::try_from(child.id()).expect("pid");
    drop(master);
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut status = None;
    while Instant::now() < deadline && status.is_none() {
        status = child.try_wait().expect("try_wait");
        std::thread::sleep(Duration::from_millis(10));
    }
    let Some(status) = status else {
        child.kill().expect("a stuck viewer is killed");
        child.wait().expect("reaped");
        panic!("the viewer did not exit within 1 s of the hangup");
    };
    assert!(
        status.code() == Some(0) || status.code() == Some(129) || status.signal().is_some(),
        "{status:?}"
    );
    // SAFETY: probes the reaped child's pid; signal 0 sends nothing.
    let probe = unsafe { libc::kill(pid, 0) };
    assert_eq!(probe, -1, "no process is left");
}

#[test]
fn a_plain_end_of_input_exits_zero() {
    let world = World::new();
    let tty = open_pty();
    let mut command = world.command();
    command
        .stdin(Stdio::null())
        .stdout(Stdio::from(tty.slave.try_clone().expect("dup")))
        .stderr(Stdio::null());
    let mut child = command.spawn().expect("greenlift starts");
    let status = wait_exit(&mut child, &tty.master, Duration::from_secs(20));
    assert_eq!(status.code(), Some(0));
}
