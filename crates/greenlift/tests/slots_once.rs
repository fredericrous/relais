//! `greenlift slots --once`, through the real binary on a scratch slot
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

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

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
            if name.starts_with("GREENLIFT_")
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
            .env("GREENLIFT_HERDR", "off")
            .env("GREENLIFT_STATE_DIR", self.root.join("state"))
            .env("GREENLIFT_CONFIG_DIR", self.root.join("config"))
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
            .expect("greenlift runs")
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
            .expect("greenlift runs");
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
        .expect("greenlift starts");
    let stdout = child.stdout.take().expect("piped stdout");
    let mut first = String::new();
    BufReader::new(stdout)
        .read_line(&mut first)
        .expect("first line");
    assert!(!first.is_empty());
    let out = child.wait_with_output().expect("greenlift ends");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        !text(&out.stderr).contains("panic"),
        "{}",
        text(&out.stderr)
    );
}

/// Seeds one programme's event store with a run this process stands for.
fn seed_live_run(world: &World) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    let store = serde_json::json!({"events": {"k": {
        "session": "00000000-0000-4000-8000-000000000001",
        "state": "started", "kind": "ended", "ticket": null,
        "started_at": now, "pid": std::process::id(), "process_start": null,
    }}});
    let dir = world.root.join("state/drive/x");
    std::fs::create_dir_all(&dir).expect("store dir");
    std::fs::write(dir.join("events.json"), store.to_string()).expect("store");
}

/// Every path under `dir` with its contents, a directory's being empty.
fn tree(dir: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.push((path.clone(), Vec::new()));
            found.extend(tree(&path));
        } else {
            let contents = std::fs::read(&path).expect("file");
            found.push((path, contents));
        }
    }
    found.sort();
    found
}

fn event_run_row(frame: &str) -> Option<&str> {
    frame.lines().find(|line| line.starts_with("event runs"))
}

#[test]
fn once_counts_a_live_event_run_and_writes_nothing_under_the_state_directory() {
    let world = World::new();
    seed_live_run(&world);
    let before = tree(&world.root.join("state"));
    let out = world.run();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    // One host slot and the default headroom of 2.
    let frame = text(&out.stdout);
    assert_eq!(
        event_run_row(&frame),
        Some("event runs: 1 of 3 running"),
        "{frame}"
    );
    assert_eq!(tree(&world.root.join("state")), before);
}

#[test]
fn once_keeps_the_row_with_a_corrupt_store_and_names_it_on_stderr() {
    let world = World::new();
    seed_live_run(&world);
    let corrupt = world.root.join("state/drive/y/events.json");
    std::fs::create_dir_all(corrupt.parent().expect("parent")).expect("store dir");
    std::fs::write(&corrupt, "{").expect("corrupt store");
    let out = world.run();
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let frame = text(&out.stdout);
    assert_eq!(
        event_run_row(&frame),
        Some("event runs: 1 of 3 (1 map unreadable)"),
        "{frame}"
    );
    assert!(stderr.contains(corrupt.to_str().expect("utf8")), "{stderr}");
}

#[test]
fn once_leaves_the_row_out_when_the_stores_cannot_be_listed() {
    let world = World::new();
    let stores = world.root.join("state/drive");
    std::fs::write(&stores, "not a directory").expect("a file");
    let out = world.run();
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let frame = text(&out.stdout);
    assert_eq!(event_run_row(&frame), None, "{frame}");
    assert!(frame.contains("host slots"), "{frame}");
    assert!(stderr.contains(stores.to_str().expect("utf8")), "{stderr}");
}

#[test]
fn a_bad_headroom_is_said_once_and_a_closed_stderr_stops_nothing() {
    let world = World::new();
    seed_live_run(&world);
    let start = || {
        world
            .command()
            .env("GREENLIFT_DRIVE_SESSION_HEADROOM", "many")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("greenlift starts")
    };
    let stderr = text(&start().wait_with_output().expect("ends").stderr);
    let said = stderr.matches("GREENLIFT_DRIVE_SESSION_HEADROOM").count();
    assert_eq!(said, 1, "{stderr}");
    let mut deaf = start();
    drop(deaf.stderr.take());
    let out = deaf.wait_with_output().expect("ends");
    assert_eq!(out.status.code(), Some(0));
    let frame = text(&out.stdout);
    assert_eq!(
        event_run_row(&frame),
        Some("event runs: 1 of 3 running"),
        "{frame}"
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
    assert!(
        stderr.trim().len() > "greenlift: slots".len() + 4,
        "{stderr}"
    );
}

/// `count` live `work` claims in the scratch state, one per ticket.
fn seed_claims(world: &World, count: u32) {
    use greenlift_programme::programme::claim::{self, ClaimKey, Contest, Store};
    let now = chrono::Utc::now().timestamp();
    let store = Store::in_state_dir(&world.root.join("state"));
    let key = ClaimKey {
        repo_key: "r".to_string(),
        slug: "p".to_string(),
    };
    let lock = store.lock(&key, claim::LOCK_WAIT, now).expect("lock");
    for n in 0..count {
        lock.claim_work(
            &format!("t{n}"),
            &format!("5e55-{n}"),
            "/r",
            Contest::Refuse,
            now,
        )
        .expect("claim");
    }
}

fn ticket_session_row(frame: &str) -> Option<&str> {
    frame
        .lines()
        .find(|line| line.starts_with("ticket sessions"))
}

/// The `ticket` rows `programme holders` lists.
fn ticket_holders(world: &World) -> usize {
    let out = Command::new(BIN)
        .args(["programme", "holders", "--json"])
        .env("GREENLIFT_HERDR", "off")
        .env("GREENLIFT_STATE_DIR", world.root.join("state"))
        .env("GREENLIFT_CONFIG_DIR", world.root.join("config"))
        .current_dir(&world.root)
        .output()
        .expect("greenlift runs");
    let listed: serde_json::Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|error| panic!("{error}: {}", text(&out.stderr)));
    listed["holds"]
        .as_array()
        .expect("holds")
        .iter()
        .filter(|hold| hold["kind"] == "ticket")
        .count()
}

#[test]
fn once_counts_the_ticket_sessions_holders_lists_under_the_event_runs() {
    let world = World::new();
    seed_claims(&world, 2);
    let out = world.run();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let frame = text(&out.stdout);
    // One host slot and the default headroom of 2.
    assert_eq!(
        ticket_session_row(&frame),
        Some("ticket sessions: 2 of 3 running"),
        "{frame}"
    );
    assert_eq!(ticket_holders(&world), 2);
    let lines: Vec<&str> = frame.lines().collect();
    assert!(lines[1].starts_with("event runs"), "{frame}");
    assert!(lines[2].starts_with("ticket sessions"), "{frame}");
}

#[test]
fn once_leaves_out_a_session_launched_into_a_cluster_actor() {
    use greenlift_programme::programme::launch::record;
    let world = World::new();
    seed_claims(&world, 2);
    let launches = record::launches_dir(&world.root.join("state"));
    std::fs::create_dir_all(&launches).expect("launches");
    let launched = serde_json::json!({
        "version": record::RECORD_VERSION, "repo": "r", "repo_key": "r", "slug": "p",
        "ticket": "t1", "session": "5e55-1", "driver": "d", "launched_at": 1,
        "actor": true, "cluster": true,
    });
    std::fs::write(
        record::record_path(&launches, "5e55-1"),
        launched.to_string(),
    )
    .expect("record");
    let frame = text(&world.run().stdout);
    assert_eq!(
        ticket_session_row(&frame),
        Some("ticket sessions: 1 of 3 running"),
        "{frame}"
    );
    assert_eq!(ticket_holders(&world), 2, "its claim is still listed");
}

#[test]
fn once_says_when_the_ticket_sessions_are_over_the_cap() {
    let world = World::new();
    seed_claims(&world, 4);
    let out = world.run();
    let frame = text(&out.stdout);
    assert_eq!(
        ticket_session_row(&frame),
        Some("ticket sessions: 4 of 3, over the cap"),
        "{frame}"
    );
}

#[test]
fn once_says_why_the_ticket_sessions_are_not_counted() {
    let world = World::new();
    let claims = world.root.join("state/claims");
    std::fs::write(&claims, "not a directory").expect("a file");
    let out = world.run();
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let frame = text(&out.stdout);
    assert_eq!(
        ticket_session_row(&frame),
        Some("ticket sessions: not counted"),
        "{frame}"
    );
    assert!(stderr.contains(claims.to_str().expect("utf8")), "{stderr}");
    assert!(
        stderr.contains("ticket sessions are not counted"),
        "{stderr}"
    );
}

#[test]
fn once_counts_a_running_session_with_no_claim_beside_an_unreadable_record() {
    use greenlift_programme::programme::launch::record;
    let world = World::new();
    let _busy = world.busy();
    let launches = record::launches_dir(&world.root.join("state"));
    let session = "0a1b2c3d-0000-4000-8000-00000000beef";
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    record::write(
        &launches,
        &record::LaunchRecord {
            version: record::RECORD_VERSION,
            repo: "alpha".into(),
            repo_key: "k".into(),
            slug: "p".into(),
            ticket: "t1".into(),
            session: session.into(),
            driver: "d".into(),
            // This process: it runs for as long as the test asks.
            pid: Some(std::process::id()),
            started: None,
            launcher_pid: None,
            launched_at: i64::try_from(now).expect("fits"),
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick: false,
        },
    )
    .expect("record");
    let out = world.run();
    let frame = text(&out.stdout);
    assert!(frame.contains("ticket sessions: 1 of 3 running"), "{frame}");

    std::fs::write(launches.join("bad.launch.json"), "not json").expect("bad record");
    let out = world.run();
    let frame = text(&out.stdout);
    assert!(frame.contains("ticket sessions: 1 of 3 running"), "{frame}");
    let stderr = text(&out.stderr);
    assert!(stderr.contains("bad.launch.json"), "{stderr}");
    assert!(
        stderr.contains("counted only if it holds a claim"),
        "{stderr}"
    );

    std::fs::remove_dir_all(&launches).expect("rm launches");
    std::fs::write(&launches, "a file").expect("launches as a file");
    let out = world.run();
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("reading the launch records"), "{stderr}");
}
