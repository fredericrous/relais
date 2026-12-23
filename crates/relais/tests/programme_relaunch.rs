//! `relais programme relaunch`: one verb for the claim and the detached
//! launch of a held ticket, through the real
//! binary on a fixture repository with a fake launcher (`RELAIS_LAUNCHER`)
//! standing in for `claude`. Every run uses a scratch `RELAIS_STATE_DIR`.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};
use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_relais");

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
/// `relais programme session` says about its own session id, then prints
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
"$RELAIS_BIN" programme session --no-fetch --session "$sid" --json > "$out/session.json" 2>/dev/null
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
            if name.starts_with("RELAIS_") || name.starts_with("CLAUDE") {
                command.env_remove(&key);
            }
        }
        // Never the person's herdr: a test launch opened viewer panes in it.
        command.env("RELAIS_HERDR", "off");
        // These commands stand in for a drive pass's own; the refusal of a
        // hand session on a tick-driven map removes it (f162).
        command.env("RELAIS_DRIVE_PASS", "1");
        command
            .env("RELAIS_STATE_DIR", &self.state)
            .env("RELAIS_LAUNCHER", &self.fake)
            .env("RELAIS_BIN", BIN)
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
        self.command(args).output().expect("relais runs")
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

    /// What `relais programme session` answers for `session` now.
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
        env.contains(&format!("RELAIS_DRIVER_SESSION={DRIVER}")),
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
        command.env_remove("RELAIS_DRIVE_PASS");
        if let Some(grant) = grant {
            command.env("RELAIS_DRIVE_GRANT", grant);
        }
        command.output().expect("relais runs")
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
    assert!(!env.contains("RELAIS_DRIVE_GRANT"), "{env}");
    assert!(!env.contains("RELAIS_DRIVE_PASS"), "{env}");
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
            .expect("relais runs");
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
