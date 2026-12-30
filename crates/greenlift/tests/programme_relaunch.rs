//! `greenlift programme relaunch`: one verb for the claim and the detached
//! launch of a held ticket, through the real
//! binary on a fixture repository with a fake launcher (`GREENLIFT_LAUNCHER`)
//! standing in for `claude`. Every run uses a scratch `GREENLIFT_STATE_DIR`.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use greenlift_core::git::git_command;
use greenlift_core::procs::LockFile;
use greenlift_core::test_support::{short_temp_dir, TempDir};
use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "# Demo\n\n## Destination\n\nShip it.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\nNone.\n\n## Not yet specified\n\nNone.\n\n## Out of scope\n\nNone.\n";

const DRIVER: &str = "sess-driver";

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
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn ticket(status: &str, blocked_by: &str, name: &str) -> String {
    format!(
        "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"{status}\"\nblocked_by = [{blocked_by}]\n+++\n# {name}\n\n## Question\n\nWhich?\n"
    )
}

/// The fake launcher: it records its argv, its environment and what
/// `greenlift programme session` says about its own session id, then prints
/// the result `RESULT` names (with `SESSION` replaced by its
/// `--session-id`) and exits `EXIT`.
const FAKE: &str = r#"#!/bin/sh
out="$FAKE_DIR"
: > "$out/argv"
for a in "$@"; do printf '%s\0' "$a" >> "$out/argv"; done
env > "$out/env"
sid=""
prev=""
for a in "$@"; do
  if [ "$prev" = "--session-id" ]; then sid="$a"; fi
  prev="$a"
done
"$GREENLIFT_BIN" programme session --no-fetch --session "$sid" --json > "$out/session.json" 2>/dev/null
if [ -n "$FAKE_TRANSCRIPT" ]; then
  mkdir -p "$CLAUDE_CONFIG_DIR/projects/x"
  printf '%s\n' "$FAKE_TRANSCRIPT" > "$CLAUDE_CONFIG_DIR/projects/x/$sid.jsonl"
fi
if [ -n "$FAKE_SLEEP" ]; then sleep "$FAKE_SLEEP"; fi
sed "s/SESSION/$sid/g" "$out/result" 2>/dev/null
touch "$out/done"
exit "${FAKE_EXIT:-0}"
"#;

/// A `greenbelay` first on `PATH` in every launch, so no test reaches the
/// real one: it logs `<pwd>|<args>` per `owner` call.
const FAKE_GREENBELAY: &str = "#!/bin/sh\nif [ \"$1\" = owner ]; then\n  echo \"$(pwd -P)|$*\" >> \"$FAKE_OWNER_LOG\"\n  if [ -n \"$FAKE_OWNER_SLEEP\" ]; then echo $$ > \"$FAKE_OWNER_LOG.pid\"; exec sleep \"$FAKE_OWNER_SLEEP\"; fi\n  exit \"${FAKE_OWNER_EXIT:-0}\"\nfi\nexit 2\n";

struct World {
    _scratch: TempDir,
    root: PathBuf,
    state: PathBuf,
    fake: PathBuf,
    out: PathBuf,
}

impl World {
    fn new(tag: &str) -> Self {
        let scratch = short_temp_dir(&format!("launch-{tag}"));
        let root = scratch.to_path_buf();
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::create_dir_all(root.join("slots")).expect("slots");
        std::fs::set_permissions(root.join("slots"), std::fs::Permissions::from_mode(0o700))
            .expect("slot dir mode");
        let repo = root.join("alpha");
        let dir = repo.join("docs/programmes/p");
        std::fs::create_dir_all(&dir).expect("programme dir");
        git(&repo, &["init", "-q"]);
        std::fs::write(dir.join("map.md"), MAP).expect("map");
        for (id, text) in [
            ("t1", ticket("closed", "", "First")),
            ("t2", ticket("open", "", "Second")),
        ] {
            std::fs::write(dir.join(format!("{id}.md")), text).expect("ticket");
        }
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let out = root.join("fake-out");
        std::fs::create_dir_all(&out).expect("fake out");
        let fake = root.join("fake-claude");
        std::fs::write(&fake, FAKE).expect("fake");
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let bin = root.join("ownerbin");
        std::fs::create_dir_all(&bin).expect("fake bin");
        let greenbelay = bin.join("greenbelay");
        std::fs::write(&greenbelay, FAKE_GREENBELAY).expect("fake greenbelay");
        std::fs::set_permissions(&greenbelay, std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
        Self {
            _scratch: scratch,
            root,
            state,
            fake,
            out,
        }
    }

    fn owner_log(&self) -> PathBuf {
        self.root.join("owner-calls.log")
    }

    fn repo(&self) -> PathBuf {
        self.root.join("alpha")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_") || name.starts_with("CLAUDE") {
                command.env_remove(&key);
            }
        }
        // Never the person's herdr: a test launch opened viewer panes in it.
        command.env("GREENLIFT_HERDR", "off");
        // These commands stand in for a drive pass's own; the refusal of a
        // hand session on a tick-driven map removes it (f162).
        command.env("GREENLIFT_DRIVE_PASS", "1");
        // Never the real host: fixed slots run no load test.
        command
            .env("GREENLIFT_CONFIG_DIR", self.root.join("config"))
            .env("GREENGATE_HOST_SLOTS", "4")
            .env("GREENHARNESS_SLOT_DIR", self.root.join("slots"))
            .env("GREENLIFT_STATE_DIR", &self.state)
            .env("GREENLIFT_LAUNCHER", &self.fake)
            .env("GREENLIFT_BIN", BIN)
            .env("FAKE_DIR", &self.out)
            .current_dir(self.repo())
            .env("FAKE_OWNER_LOG", self.owner_log())
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    self.root.join("ownerbin").display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .arg("programme")
            .args(args);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("greenlift runs")
    }

    fn claim(&self, id: &str, session: &str) {
        let repo = self.repo();
        let out = self.run(&[
            "claim",
            "p",
            id,
            "--dir",
            repo.to_str().expect("utf8"),
            "--session",
            session,
        ]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    }

    fn result(&self, result_text: &str, is_error: bool) {
        self.result_as(result_text, is_error, "SESSION");
    }

    /// A result naming `session_id` (`SESSION` becomes the launched id).
    fn result_as(&self, result_text: &str, is_error: bool, session_id: &str) {
        let doc = serde_json::json!({
            "type": "result",
            "subtype": "success",
            "is_error": is_error,
            "session_id": session_id,
            "result": result_text,
        });
        std::fs::write(self.out.join("result"), doc.to_string()).expect("result");
    }

    fn fake_ran(&self) -> bool {
        self.out.join("argv").exists()
    }

    /// What `greenlift programme session` answers for `session` now.
    fn holds(&self, session: &str) -> Value {
        let repo = self.repo();
        let out = self.run(&[
            "session",
            "--no-fetch",
            "--session",
            session,
            "--dir",
            repo.to_str().expect("utf8"),
            "--json",
        ]);
        serde_json::from_slice(&out.stdout).expect("session json")
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

impl World {
    fn relaunch(&self, id: &str, session: &str) -> Output {
        let repo = self.repo();
        self.run(&[
            "relaunch",
            "p",
            id,
            "--dir",
            repo.to_str().expect("utf8"),
            "--session",
            session,
        ])
    }

    fn wait_fake(&self) {
        let start = Instant::now();
        while !self.out.join("done").exists() {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "fake never ended"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[test]
fn relaunch_claims_and_launches_detached_with_the_caller_as_driver() {
    let world = World::new("relaunch-ok");
    world.result("worked\nDONE https://example.com/pull/7", false);
    let out = world.relaunch("t2", DRIVER);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).starts_with("started "),
        "{}",
        text(&out.stdout)
    );
    world.wait_fake();
    let env = std::fs::read_to_string(world.out.join("env")).expect("env");
    assert!(
        env.contains(&format!("GREENLIFT_DRIVER_SESSION={DRIVER}")),
        "{env}"
    );
}

#[test]
fn relaunch_stops_with_json_when_another_live_session_holds_the_ticket() {
    let world = World::new("relaunch-held");
    world.claim("t2", "sess-other");
    let out = world.relaunch("t2", DRIVER);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    let facts: Value = serde_json::from_slice(&out.stdout).expect("one JSON line");
    assert_eq!(facts["stopped"], "claimed", "{facts}");
    assert_eq!(facts["holder"], "sess-other", "{facts}");
    assert!(!world.fake_ran(), "nothing may start");
    // The claim was not stolen.
    assert_eq!(world.holds("sess-other")["programme"]["ticket"], "t2");
}

#[test]
fn relaunch_stops_with_json_when_the_ticket_is_not_open() {
    let world = World::new("relaunch-closed");
    let out = world.relaunch("t1", DRIVER);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    let facts: Value = serde_json::from_slice(&out.stdout).expect("one JSON line");
    assert_eq!(facts["stopped"], "not_open", "{facts}");
    assert_eq!(facts["closed"], true, "{facts}");
    assert!(!world.fake_ran());
}

impl World {
    /// The map as the tick drives it, committed.
    fn standing(&self) {
        let repo = self.repo();
        let map = repo.join("docs/programmes/p/map.md");
        std::fs::write(&map, format!("+++\nstatus = \"standing\"\n+++\n{MAP}")).expect("map");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "standing"]);
    }

    /// `relaunch` as an event run: no pass proof, and `grant` when it has one.
    fn relaunch_granted(&self, id: &str, grant: Option<&str>) -> Output {
        let repo = self.repo();
        let mut command = self.command(&[
            "relaunch",
            "p",
            id,
            "--dir",
            repo.to_str().expect("utf8"),
            "--session",
            DRIVER,
        ]);
        command.env_remove("GREENLIFT_DRIVE_PASS");
        if let Some(grant) = grant {
            command.env("GREENLIFT_DRIVE_GRANT", grant);
        }
        command.output().expect("greenlift runs")
    }
}

#[test]
fn an_event_run_relaunches_its_ticket_on_a_standing_map() {
    let world = World::new("relaunch-grant");
    world.standing();
    world.result("worked\nDONE https://example.com/pull/7", false);
    let out = world.relaunch_granted("t2", Some("p/t2"));
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    world.wait_fake();
    // The ticket session it started carries no grant: it cannot claim another.
    let env = std::fs::read_to_string(world.out.join("env")).expect("env");
    assert!(!env.contains("GREENLIFT_DRIVE_GRANT"), "{env}");
    assert!(!env.contains("GREENLIFT_DRIVE_PASS"), "{env}");
}

#[test]
fn a_grant_for_another_ticket_or_none_is_refused_on_a_standing_map() {
    let world = World::new("relaunch-no-grant");
    world.standing();
    for grant in [None, Some("p/t1"), Some("q/t2")] {
        let out = world.relaunch_granted("t2", grant);
        assert_eq!(
            out.status.code(),
            Some(8),
            "{grant:?}: {}",
            text(&out.stderr)
        );
        assert!(
            text(&out.stderr).contains("is driven by the tick"),
            "{}",
            text(&out.stderr)
        );
    }
    assert!(!world.fake_ran(), "nothing may start");
}

#[test]
fn a_grant_does_not_lift_a_pause() {
    let world = World::new("relaunch-grant-paused");
    let repo = world.repo();
    let map = repo.join("docs/programmes/p/map.md");
    std::fs::write(
        &map,
        format!(
            "+++\nstatus = \"standing\"\npause = {{ reason = \"hold\", until = \"2999-01-01\" }}\n+++\n{MAP}"
        ),
    )
    .expect("map");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "paused"]);
    let out = world.relaunch_granted("t2", Some("p/t2"));
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert!(!world.fake_ran(), "nothing may start");
}

#[test]
fn a_grant_does_not_steal_a_live_claim() {
    let world = World::new("relaunch-grant-held");
    world.claim("t2", "sess-other");
    world.standing();
    let out = world.relaunch_granted("t2", Some("p/t2"));
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert!(!world.fake_ran(), "nothing may start");
}

impl World {
    /// The kill switch, as the person sets it.
    fn stop_orchestrator(&self) {
        let command = self.command(&[]);
        let program = command.get_program().to_owned();
        let mut stop = Command::new(program);
        for (key, value) in command.get_envs() {
            match value {
                Some(value) => stop.env(key, value),
                None => stop.env_remove(key),
            };
        }
        let out = stop
            .current_dir(self.repo())
            .args(["orchestrator", "stop", "--reason", "test"])
            .output()
            .expect("greenlift runs");
        assert!(out.status.success(), "{}", text(&out.stderr));
    }
}

/// `relaunch` on a world whose launch cannot succeed: it says so on stdout,
/// and another session can claim the ticket at once.
fn assert_launch_failed(world: &World, out: &Output, code: i32) {
    assert_eq!(out.status.code(), Some(code), "{}", text(&out.stderr));
    let facts: Value = serde_json::from_slice(&out.stdout).expect("one JSON line");
    assert_eq!(facts["stopped"], "launch_failed", "{facts}");
    assert_eq!(facts["ticket"], "t2", "{facts}");
    assert!(!world.fake_ran(), "nothing may start");
    world.claim("t2", "sess-retry");
}

#[test]
fn a_launcher_that_cannot_start_is_said_as_launch_failed_and_leaves_no_claim() {
    let world = World::new("relaunch-no-launcher");
    std::fs::remove_file(&world.fake).expect("fake");
    let out = world.relaunch("t2", DRIVER);
    assert_launch_failed(&world, &out, 1);
}

#[test]
fn a_stopped_orchestrator_is_said_as_launch_failed_and_leaves_no_claim() {
    let world = World::new("relaunch-stopped");
    world.stop_orchestrator();
    let out = world.relaunch("t2", DRIVER);
    assert!(
        text(&out.stderr).contains("orchestrator stopped"),
        "{}",
        text(&out.stderr)
    );
    assert_launch_failed(&world, &out, 3);
}

#[test]
fn a_launch_that_errors_after_the_claim_is_said_as_launch_failed_too() {
    let world = World::new("relaunch-error");
    // The launch record cannot be written, which a launch elsewhere needs:
    // `launch` returns an error, not an outcome.
    let launches = world.state.join("launches");
    std::fs::write(&launches, "not a directory").expect("launches");
    let out = world.relaunch("t2", DRIVER);
    assert!(
        text(&out.stderr).contains("the record was not written"),
        "{}",
        text(&out.stderr)
    );
    assert_launch_failed(&world, &out, 1);
}

#[test]
fn a_failed_launch_keeps_the_claim_the_session_already_held() {
    let world = World::new("relaunch-own-claim");
    world.claim("t2", DRIVER);
    world.stop_orchestrator();
    let out = world.relaunch("t2", DRIVER);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert_eq!(world.holds(DRIVER)["programme"]["ticket"], "t2");
}

/// A host of one place: one slot and no headroom.
const ONE_PLACE: [(&str, &str); 2] = [
    ("GREENGATE_HOST_SLOTS", "1"),
    ("GREENLIFT_DRIVE_SESSION_HEADROOM", "0"),
];

impl World {
    /// Another open ticket of the map, committed.
    fn add_ticket(&self, id: &str) {
        let repo = self.repo();
        let path = repo.join(format!("docs/programmes/p/{id}.md"));
        std::fs::write(path, ticket("open", "", id)).expect("ticket");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", id]);
    }

    fn relaunch_command(&self, id: &str, session: &str, env: &[(&str, &str)]) -> Command {
        let repo = self.repo();
        let mut command = self.command(&[
            "relaunch",
            "p",
            id,
            "--dir",
            repo.to_str().expect("utf8"),
            "--session",
            session,
        ]);
        command.envs(env.iter().copied());
        command
    }

    fn relaunch_on(&self, id: &str, env: &[(&str, &str)]) -> Output {
        self.relaunch_command(id, DRIVER, env)
            .output()
            .expect("greenlift runs")
    }

    fn starts_lock(&self) -> PathBuf {
        self.state.join("orchestrator/starts.lock")
    }

    fn claimed(&self, session: &str) -> bool {
        self.holds(session)["programme"]["ticket"].is_string()
    }
}

/// A full host: exit 3, one JSON line with the counts, nothing claimed or
/// started.
fn assert_host_full(world: &World, out: &Output, sessions: u32, cap: u32) {
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    let facts: Value = serde_json::from_str(&stdout).expect("one JSON line");
    assert_eq!(facts["stopped"], "host_full", "{facts}");
    assert_eq!(facts["sessions"], sessions, "{facts}");
    assert_eq!(facts["cap"], cap, "{facts}");
    let reason = format!("host full ({sessions} of {cap}); see greenlift programme watch --all");
    assert_eq!(facts["reason"], reason.as_str(), "{facts}");
    assert!(
        text(&out.stderr).contains("next: greenlift programme relaunch p t2 --dir "),
        "{}",
        text(&out.stderr)
    );
    assert!(!world.claimed(DRIVER), "no claim may be left");
    assert!(!world.fake_ran(), "nothing may start");
}

#[test]
fn relaunch_at_the_cap_is_refused_and_claims_nothing() {
    let world = World::new("relaunch-full");
    world.add_ticket("t3");
    world.claim("t3", "sess-other");
    let out = world.relaunch_on("t2", &ONE_PLACE);
    assert_host_full(&world, &out, 1, 1);
}

#[test]
fn relaunch_with_no_slot_manager_has_one_place() {
    let world = World::new("relaunch-no-slots");
    world.add_ticket("t3");
    world.claim("t3", "sess-other");
    let out = world.relaunch_on("t2", &[("GREENGATE_HOST_SLOTS", "0")]);
    assert_host_full(&world, &out, 1, 1);
    // The cap of 1 is the fallback, not the host's size.
    let stderr = text(&out.stderr);
    assert!(stderr.contains("greenlift: no host slots ("), "{stderr}");
}

#[test]
fn relaunch_does_not_count_the_tickets_own_claim() {
    let world = World::new("relaunch-own-place");
    world.add_ticket("t3");
    world.claim("t2", DRIVER);
    world.claim("t3", "sess-other");
    world.result("DONE https://example.com/pull/7", false);
    let out = world.relaunch_on(
        "t2",
        &[
            ("GREENGATE_HOST_SLOTS", "2"),
            ("GREENLIFT_DRIVE_SESSION_HEADROOM", "0"),
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    world.wait_fake();
}

#[test]
fn relaunch_at_the_cap_says_the_kill_switch_before_the_host() {
    let world = World::new("relaunch-full-stopped");
    world.add_ticket("t3");
    world.claim("t3", "sess-other");
    world.stop_orchestrator();
    let out = world.relaunch_on("t2", &ONE_PLACE);
    assert!(
        text(&out.stderr).contains("orchestrator stopped"),
        "{}",
        text(&out.stderr)
    );
    assert_launch_failed(&world, &out, 3);
}

#[test]
fn relaunch_with_unreadable_claims_is_an_error_that_starts_nothing() {
    let world = World::new("relaunch-blind");
    let blind = world.state.join("claims/elsewhere/q");
    std::fs::create_dir_all(&blind).expect("claims");
    std::fs::set_permissions(&blind, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    let out = world.relaunch_on("t2", &[]);
    std::fs::set_permissions(&blind, std::fs::Permissions::from_mode(0o700)).expect("chmod");
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    assert!(!world.claimed(DRIVER), "no claim may be left");
    assert!(!world.fake_ran(), "nothing may start");
}

#[test]
fn two_relaunches_with_one_place_left_start_one() {
    let world = World::new("relaunch-race");
    world.add_ticket("t3");
    world.result("DONE https://example.com/pull/7", false);
    let spawn = |id: &str, session: &str| {
        world
            .relaunch_command(id, session, &ONE_PLACE)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("greenlift runs")
    };
    let first = spawn("t2", "sess-a");
    let second = spawn("t3", "sess-b");
    let mut codes: Vec<Option<i32>> = [first, second]
        .into_iter()
        .map(|child| child.wait_with_output().expect("ends").status.code())
        .collect();
    codes.sort_unstable();
    assert_eq!(codes, [Some(0), Some(3)]);
    let store = greenlift_programme::programme::claim::Store::in_state_dir(&world.state);
    let now = chrono::Utc::now().timestamp();
    assert_eq!(
        store
            .live_work_claims(now, &Default::default())
            .expect("claims"),
        1
    );
}

/// The programme's claim lock file.
fn find_lock(dir: &Path) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()? {
        let path = entry.ok()?.path();
        if path.is_dir() {
            if let Some(found) = find_lock(&path) {
                return Some(found);
            }
        } else if path.file_name().is_some_and(|n| n == ".lock") {
            return Some(path);
        }
    }
    None
}

#[test]
fn relaunch_holds_the_starts_lock_until_its_claim_is_written() {
    let world = World::new("relaunch-lock-span");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let lock = find_lock(&world.state.join("claims")).expect("a programme lock file");
    let held = LockFile::try_acquire(&lock)
        .expect("lock opens")
        .expect("lock is free");
    let mut child = world
        .relaunch_command("t2", DRIVER, &[])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("greenlift runs");
    let starts = world.starts_lock();
    std::fs::create_dir_all(starts.parent().expect("parent")).expect("dir");
    let free = || LockFile::try_acquire(&starts).expect("opens").is_some();
    let deadline = Instant::now() + Duration::from_secs(20);
    while free() {
        assert!(Instant::now() < deadline, "starts.lock never taken");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(!free(), "let go before the claim was written");
    drop(held);
    assert!(child.wait().expect("ends").success());
    world.wait_fake();
}

#[test]
fn an_interrupt_during_the_wait_for_the_starts_lock_exits_130() {
    use std::io::{BufRead, BufReader, Read};
    let world = World::new("relaunch-interrupt");
    let starts = world.starts_lock();
    std::fs::create_dir_all(starts.parent().expect("parent")).expect("dir");
    let _held = LockFile::try_acquire(&starts)
        .expect("opens")
        .expect("free");
    let mut child = world
        .relaunch_command("t2", DRIVER, &[])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("greenlift runs");
    // Kept open to the end: a closed stderr would fail the child's next line.
    let mut stderr = BufReader::new(child.stderr.take().expect("stderr"));
    let waiting = stderr
        .by_ref()
        .lines()
        .map(|line| line.expect("stderr"))
        .find(|line| line.contains("waiting up to"));
    assert_eq!(
        waiting.as_deref(),
        Some("greenlift: another drive is starting tickets; waiting up to 60 s")
    );
    let kill = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("kill");
    assert!(kill.success());
    let mut stdout = String::new();
    child
        .stdout
        .take()
        .expect("stdout")
        .read_to_string(&mut stdout)
        .expect("stdout");
    let mut rest = String::new();
    stderr.read_to_string(&mut rest).expect("stderr");
    assert_eq!(child.wait().expect("ends").code(), Some(130), "{rest}");
    assert_eq!(rest, "");
    assert_eq!(stdout, "");
    assert!(!world.claimed(DRIVER), "no claim may be left");
    assert!(!world.fake_ran(), "nothing may start");
}
