//! `relais slots --once`, through the real binary on a scratch slot
//! directory: a holder and a queued job both drawn, a reader that stops
//! after one line, and a slot directory that cannot be used. Every run pins
//! the state, config and slot directories to scratch values; the holder and
//! the queued job are real leases and tickets this process keeps until the
//! child has answered.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use greenharness_slots::{Holder, Lease, Machine, Poll, Sizing, Waiter};
use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_relais");

struct World {
    _scratch: TempDir,
    root: PathBuf,
}

impl World {
    fn new() -> Self {
        let scratch = short_temp_dir("slots");
        let root = scratch.to_path_buf();
        for sub in ["state", "config"] {
            std::fs::create_dir_all(root.join(sub)).expect("scratch dir");
        }
        Self {
            _scratch: scratch,
            root,
        }
    }

    fn slots(&self) -> PathBuf {
        self.root.join("slots")
    }

    fn command(&self) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("RELAIS_")
                || name.starts_with("CLAUDE")
                || name.starts_with("GREENGATE_")
                || name.starts_with("GREENHARNESS_")
                || name == "COLUMNS"
                || name == "LINES"
                || name == "NO_COLOR"
            {
                command.env_remove(&key);
            }
        }
        command
            .env("RELAIS_HERDR", "off")
            .env("RELAIS_STATE_DIR", self.root.join("state"))
            .env("RELAIS_CONFIG_DIR", self.root.join("config"))
            .env("GREENGATE_HOST_SLOTS", "1")
            .env("GREENHARNESS_SLOT_DIR", self.slots())
            .env("LANG", "en_US.UTF-8")
            .env("TERM", "xterm-256color")
            .args([
                "slots", "--once", "--ascii", "--width", "80", "--height", "12",
            ]);
        command
    }

    fn run(&self) -> Output {
        self.command()
            .stdin(Stdio::null())
            .output()
            .expect("relais runs")
    }

    fn holder(&self, repo: &str, command: &str) -> Holder {
        Holder {
            pid: std::process::id(),
            tool: "test".to_string(),
            repo: repo.to_string(),
            command: command.to_string(),
            session: format!("{repo}-session"),
            started_ms: greenharness_slots::now_ms(),
            jobs: None,
        }
    }

    fn waiter(&self, repo: &str, command: &str) -> Waiter {
        self.join(self.holder(repo, command))
    }

    fn join(&self, holder: Holder) -> Waiter {
        Waiter::new_in_on(
            &self.slots(),
            Sizing::Fixed(1),
            1,
            holder,
            Machine { cores: 6 },
        )
        .expect("join the queue")
    }

    /// The one slot, held by a job that queued 5 s before its grant, and one
    /// job waiting behind it.
    fn busy(&self) -> (Lease, Waiter) {
        let mut holding = self.holder("holding-repo", "cargo holding");
        holding.started_ms -= 5_000;
        let mut first = self.join(holding);
        let Poll::Granted(lease) = first.poll().expect("poll") else {
            panic!("a free slot admits");
        };
        let mut second = self.waiter("queued-repo", "cargo queued");
        assert!(matches!(second.poll().expect("poll"), Poll::Waiting(_)));
        (lease, second)
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn once_draws_the_holder_and_the_queued_job() {
    let world = World::new();
    let _busy = world.busy();
    let out = world.run();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let frame = text(&out.stdout);
    assert!(frame.contains("holding-repo - cargo holding"), "{frame}");
    assert!(frame.contains("#1 queued-repo - cargo queued"), "{frame}");
    assert!(frame.contains("1 of 1 running"), "{frame}");
    assert!(frame.lines().any(|line| line == "running"), "{frame}");
    assert!(frame.lines().any(|line| line == "waiting (1)"), "{frame}");
    assert!(frame.contains(" - waited "), "{frame}");
    assert!(!frame.contains('\u{1b}'), "{frame:?}");
}

#[test]
fn once_counts_the_cargo_commands_outside_the_slots() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new();
    let _busy = world.busy();
    let bin = world.root.join("bin");
    std::fs::create_dir_all(&bin).expect("bin dir");
    let ps = bin.join("ps");
    std::fs::write(&ps, "#!/bin/sh\necho ' 10 1 /x/bin/cargo'\n").expect("fake ps");
    std::fs::set_permissions(&ps, std::fs::Permissions::from_mode(0o755)).expect("executable");
    // A loaded host can hold even this `ps` past the scan's deadline, which
    // rightly leaves the row out: ask again.
    let mut frame = String::new();
    for _ in 0..10 {
        let out = world
            .command()
            .env("PATH", &bin)
            .stdin(Stdio::null())
            .output()
            .expect("relais runs");
        frame = text(&out.stdout);
        if frame.contains("outside slots") {
            break;
        }
    }
    assert!(
        frame.contains("  outside slots: 1 cargo command\n"),
        "{frame}"
    );
}

#[test]
fn a_reader_that_stops_after_one_line_leaves_exit_zero_and_no_panic() {
    let world = World::new();
    let _busy = world.busy();
    let mut child = world
        .command()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("relais starts");
    let stdout = child.stdout.take().expect("piped stdout");
    let mut first = String::new();
    BufReader::new(stdout)
        .read_line(&mut first)
        .expect("first line");
    assert!(!first.is_empty());
    let out = child.wait_with_output().expect("relais ends");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        !text(&out.stderr).contains("panic"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn an_unusable_slot_directory_exits_one_with_the_cause() {
    let world = World::new();
    std::fs::write(world.slots(), "not a directory").expect("a file");
    let out = world.run();
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    let stderr = text(&out.stderr);
    assert!(stderr.contains("slots"), "{stderr}");
    assert!(stderr.trim().len() > "relais: slots".len() + 4, "{stderr}");
}
