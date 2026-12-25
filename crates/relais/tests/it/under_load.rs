//! `scripts/under-load.sh` loads the CPU while a command runs. These tests
//! fail when a burner outlives its command: four `yes` once ran for hours.

use std::io::Read;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_secs(30);

fn script() -> PathBuf {
    let found = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|dir| dir.join("scripts/under-load.sh"))
        .find(|path| path.is_file());
    found.expect("scripts/under-load.sh")
}

/// The result of `work`, or a panic at the deadline: a test that hangs never
/// reaches the drop that kills its load.
fn by_deadline<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (send, done) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(work()); // the test stopped waiting at its deadline
    });
    done.recv_timeout(DEADLINE).expect(what)
}

/// The script in a process group of its own. The group is killed on drop, so
/// a failed test leaves no burner.
struct Loaded {
    child: Child,
    marker: String,
}

impl Loaded {
    /// Runs `command` under two burners. Its stdin stays open until `finish`.
    fn start(name: &str, command: &[&str]) -> Self {
        let marker = format!("{name}-{}", std::process::id());
        let child = Command::new(script())
            .arg("2")
            .args(command)
            .arg(&marker)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run the script");
        Self { child, marker }
    }

    /// A burner is a fork of the script, so it has the script's arguments;
    /// the command itself no longer has the script's name.
    fn burners(&self) -> Vec<String> {
        let out = Command::new("pgrep")
            .args(["-f", &format!("under-load.sh 2 .*{}$", self.marker)])
            .output()
            .expect("pgrep");
        // 1 is "none"; above it pgrep could not look.
        assert!(matches!(out.status.code(), Some(0 | 1)), "{out:?}");
        let pids = String::from_utf8(out.stdout).expect("utf-8");
        pids.lines().map(str::to_owned).collect()
    }

    fn wait_for_burners(&self, wanted: usize) -> Vec<String> {
        let start = Instant::now();
        loop {
            let found = self.burners();
            if found.len() == wanted {
                return found;
            }
            assert!(
                start.elapsed() < DEADLINE,
                "{wanted} burners wanted, {found:?} found"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits for the command's first line. Until the `exec`, the script and its
    /// subshells look like burners.
    fn wait_for_command(&mut self) {
        let mut stdout = self.child.stdout.take().expect("stdout");
        let (line, stdout) = by_deadline("the command starts", move || {
            let mut line = [0; 3];
            let read = stdout.read_exact(&mut line).map(|()| line);
            (read, stdout)
        });
        assert_eq!(&line.expect("the command runs"), b"up\n");
        self.child.stdout = Some(stdout);
    }

    fn finish(&mut self) -> ExitStatus {
        drop(self.child.stdin.take());
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().expect("wait") {
                return status;
            }
            assert!(start.elapsed() < DEADLINE, "the command does not end");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        let group = format!("-{}", self.child.id());
        let mut kill = Command::new("kill");
        kill.args(["-KILL", "--", &group]).stderr(Stdio::null());
        let _ = kill.status(); // not found: the group has ended already
        let _ = self.child.wait(); // reaped already, or killed just above
    }
}

#[test]
fn the_load_ends_with_the_command_and_keeps_its_status() {
    for (name, code) in [("passes", 0), ("fails", 101)] {
        let body = format!("echo up; read _; exit {code}");
        let mut run = Loaded::start(name, &["sh", "-c", &body]);
        run.wait_for_command();
        run.wait_for_burners(2);
        assert_eq!(run.finish().code(), Some(code));
        run.wait_for_burners(0);
    }
}

#[test]
fn the_load_ends_when_the_command_is_killed() {
    let mut run = Loaded::start("killed", &["sh", "-c", "echo up; read _"]);
    run.wait_for_command();
    run.wait_for_burners(2);
    run.child.kill().expect("kill");
    assert_eq!(run.finish().signal(), Some(9));
    run.wait_for_burners(0);
}

#[test]
fn a_burner_is_neither_a_child_of_the_command_nor_a_holder_of_its_output() {
    let mut run = Loaded::start("apart", &["sh", "-c", "echo up; exec >&- 2>&-; read _"]);
    run.wait_for_command();
    let command = run.child.id().to_string();
    for burner in run.wait_for_burners(2) {
        let out = Command::new("ps")
            .args(["-o", "ppid=", "-p", &burner])
            .output()
            .expect("ps");
        let parent = String::from_utf8(out.stdout).expect("utf-8");
        assert!(!parent.trim().is_empty(), "burner {burner} is gone");
        assert_ne!(parent.trim(), command);
    }

    let mut stdout = run.child.stdout.take().expect("stdout");
    let mut stderr = run.child.stderr.take().expect("stderr");
    let read = by_deadline("the output closes while the burners run", move || {
        let (mut out, mut err) = (String::new(), String::new());
        stdout.read_to_string(&mut out)?;
        stderr.read_to_string(&mut err)?;
        Ok::<_, std::io::Error>((out, err))
    });
    let (out, err) = read.expect("read");
    assert_eq!(out, "");
    assert_eq!(err, "under-load: 2 burners run until the command ends\n");
    assert_eq!(run.burners().len(), 2);
}

#[test]
fn a_command_that_does_not_exist_leaves_no_load() {
    let mut run = Loaded::start("missing", &["/nonexistent/command"]);
    // The shell's own answer: macOS's `sh` says 126 for a missing path.
    let code = run.finish().code();
    assert!(matches!(code, Some(126 | 127)), "{code:?}");
    run.wait_for_burners(0);
}

#[test]
fn bad_usage_is_refused() {
    for args in [
        &[][..],
        &["2"],
        &["0", "true"],
        &["x", "true"],
        &["", "true"],
    ] {
        let out = Command::new(script()).args(args).output().expect("run");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(said.starts_with("usage: under-load.sh"), "{said}");
    }
}

#[test]
fn help_is_not_an_error() {
    for flag in ["-h", "--help"] {
        let out = Command::new(script()).arg(flag).output().expect("run");
        assert!(out.status.success(), "{flag}: {out:?}");
        assert!(out.stdout.starts_with(b"usage: under-load.sh"), "{out:?}");
    }
}
