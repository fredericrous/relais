//! `greenlift programme drive`: one pass of the drive loop, through the real
//! binary on a fixture repository with a bare origin and a fake `claude` on
//! `PATH` (never `GREENLIFT_LAUNCHER`, which would make every session an
//! actor). Every run pins `GREENLIFT_STATE_DIR`, `GREENLIFT_CONFIG_DIR`,
//! `GREENGATE_HOST_SLOTS` and `GREENHARNESS_SLOT_DIR` to scratch values.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use greenlift_core::git::git_command;
use greenlift_core::procs::LockFile;
use greenlift_core::test_support::{shell_script, short_temp_dir, TempDir};
use greenlift_programme::programme::par::PARALLEL;
use greenlift_programme::programme::stranded::ledger::{Judged, Ledger};
use greenlift_programme::programme::stranded::Class;
use serde_json::Value;

mod pty;

use pty::{alive, GroupOnFailure, StuckGit, Transcript, STUCK_GIT};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-06\"\n+++\n# Demo\n\n## Destination\n\nShip it.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\nNone.\n\n## Not yet specified\n\nNone.\n\n## Out of scope\n\nNone.\n";

/// The fake `claude`: a ticket session answers by its ticket id (t1 `DONE`,
/// t2 no report, t3 `HELD`); a model run of the tick records its model and
/// event and answers `DONE none`. With `FAKE_GATE` set, a model run first waits
/// for that file, so a test decides when the run ends; it gives up, with no
/// answer, after 60 s or once the scratch directory is gone.
const FAKE: &str = r#"if [ -n "$FAKE_SLEEP" ]; then sleep "$FAKE_SLEEP"; fi
brief=""
model=""
sid=""
prev=""
for a in "$@"; do
  if [ "$prev" = "-p" ]; then brief="$a"; fi
  if [ "$prev" = "--model" ]; then model="$a"; fi
  if [ "$prev" = "--session-id" ]; then sid="$a"; fi
  prev="$a"
done
case "$brief" in
  "You are a model run of the greenlift tick"*)
    printf '%s\t%s\n' "$model" "$(printf '%s' "$brief" | sed -n 's/^Event: \([a-z]*\)\..*/\1/p' | head -1)" >> "$FAKE_DIR/runs"
    printf '%s' "$brief" > "$FAKE_DIR/brief-$sid"
    if [ -n "$FAKE_GATE" ]; then
      tries=0
      while [ ! -e "$FAKE_GATE" ]; do
        if [ ! -d "$FAKE_DIR" ] || [ "$tries" -ge 600 ]; then
          echo "fake claude: gave up on FAKE_GATE $FAKE_GATE" >&2
          exit 1
        fi
        tries=$((tries + 1))
        sleep 0.1
      done
    fi
    if [ -n "$FAKE_NET_DOWN" ]; then
      printf '{"type":"result","is_error":true,"session_id":"%s","terminal_reason":"api_error","result":"API Error: Connection refused (ECONNREFUSED)"}\n' "$sid"
      exit 1
    fi
    if [ -n "$FAKE_DISK_FULL" ]; then
      printf '{"type":"result","is_error":true,"session_id":"%s","result":"Error: ENOSPC: no space left on device, write"}\n' "$sid"
      exit 1
    fi
    if [ -n "$FAKE_FAIL_RUNS" ]; then
      printf '{"type":"result","is_error":true,"session_id":"%s","result":"rate limited"}\n' "$sid"
      exit 1
    fi
    if [ -n "$FAKE_RELAUNCH" ]; then
      set -- $(printf '%s' "$brief" | sed -n 's/.*`greenlift programme relaunch \([^ ]*\) \([^ ]*\) --session \([^ `]*\)`.*/\1 \2 \3/p' | head -1)
      if [ -n "$3" ]; then
        if ! "$FAKE_RELAUNCH" programme relaunch "$1" "$2" --session "$3" > /dev/null 2>&1; then
          printf '{"type":"result","is_error":false,"session_id":"%s","result":"full\\nHELD wait: no host place"}\n' "$sid"
          exit 0
        fi
      fi
    fi
    if [ -n "$FAKE_SAY" ]; then
      printf '{"type":"result","is_error":false,"session_id":"%s","result":"%s"}\n' "$sid" "$FAKE_SAY"
      exit 0
    fi
    if [ -n "$FAKE_HELD_RUNS" ]; then
      printf '{"type":"result","is_error":false,"session_id":"%s","result":"read\\nHELD person: a secret"}\n' "$sid"
      exit 0
    fi
    printf '{"type":"result","is_error":false,"session_id":"%s","result":"done\\nDONE none"}\n' "$sid"
    ;;
  *"Do ticket "*)
    printf '%s' "$brief" > "$FAKE_DIR/brief-$sid"
    # With `FAKE_TICKET_NET` a ticket session never reaches the API.
    if [ -n "$FAKE_TICKET_NET" ]; then
      printf '{"type":"result","is_error":true,"session_id":"%s","result":"API Error: getaddrinfo ENOTFOUND api.anthropic.com"}\n' "$sid"
      exit 1
    fi
    # With `FAKE_TICKETS` set a ticket session runs until the test ends it.
    if [ -n "$FAKE_TICKETS" ]; then
      tries=0
      while [ ! -e "$FAKE_DIR/end-$sid" ] && [ -d "$FAKE_DIR" ] && [ "$tries" -lt 600 ]; do
        tries=$((tries + 1))
        sleep 0.1
      done
      printf '{"type":"result","is_error":false,"session_id":"%s","result":"I stopped"}\n' "$sid"
      exit 0
    fi
    ;;
esac
case "$brief" in
  "You are a model run of the greenlift tick"*) ;;
  *"Do ticket t1 "*) printf '{"type":"result","is_error":false,"session_id":"%s","result":"finished\\nDONE 11"}\n' "$sid" ;;
  *"Do ticket t3 "*) printf '{"type":"result","is_error":false,"session_id":"%s","result":"stuck\\n%s"}\n' "$sid" "${FAKE_T3:-HELD needs a secret}" ;;
  *) printf '{"type":"result","is_error":false,"session_id":"%s","result":"I stopped"}\n' "$sid" ;;
esac
exit 0
"#;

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

struct World {
    _scratch: TempDir,
    root: PathBuf,
    state: PathBuf,
    bin_dir: PathBuf,
    out: PathBuf,
}

impl World {
    fn new(tag: &str) -> Self {
        let scratch = short_temp_dir(&format!("drive-{tag}"));
        let root = scratch.to_path_buf();
        let state = root.join("state");
        for sub in ["state", "config", "slots", "bin", "fake-out"] {
            std::fs::create_dir_all(root.join(sub)).expect("scratch dir");
        }
        std::fs::set_permissions(root.join("slots"), std::fs::Permissions::from_mode(0o700))
            .expect("slot dir mode");
        let repo = root.join("alpha");
        let dir = repo.join("docs/programmes/p");
        std::fs::create_dir_all(&dir).expect("programme dir");
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("map.md"), MAP).expect("map");
        for (id, text) in [
            ("t1", ticket("open", "", "One")),
            ("t2", ticket("open", "", "Two")),
            ("t3", ticket("open", "", "Three")),
            ("t4", ticket("open", "\"t1\"", "Four, blocked by One")),
        ] {
            std::fs::write(dir.join(format!("{id}.md")), text).expect("ticket");
        }
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let origin = root.join("origin.git");
        git(
            &root,
            &[
                "clone",
                "-q",
                "--bare",
                repo.to_str().expect("utf8"),
                origin.to_str().expect("utf8"),
            ],
        );
        git(
            &repo,
            &["remote", "add", "origin", origin.to_str().expect("utf8")],
        );
        git(&repo, &["fetch", "-q", "origin"]);
        git(&repo, &["remote", "set-head", "origin", "main"]);
        let fake = root.join("bin/claude");
        // Primed: a sibling test's forked child may still hold its write handle.
        shell_script(&fake, FAKE);
        Self {
            out: root.join("fake-out"),
            bin_dir: root.join("bin"),
            _scratch: scratch,
            root,
            state,
        }
    }

    fn repo(&self) -> PathBuf {
        self.root.join("alpha")
    }

    fn map_dir(&self) -> PathBuf {
        self.repo().join("docs/programmes/p")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = self.greenlift();
        command.arg("programme").args(args);
        command
    }

    /// The binary with a scrubbed environment and the scratch directories.
    fn greenlift(&self) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_") || name.starts_with("CLAUDE") {
                command.env_remove(&key);
            }
        }
        // Never the person's herdr: a test launch opened viewer panes in it.
        command.env("GREENLIFT_HERDR", "off");
        // Never the real API: the gate is on only in the tests that set it.
        command.env("GREENLIFT_API_PROBE", "off");
        // Never the person's cluster: a world lists its own fake's actors.
        command.env_remove("KATE");
        // A world whose origin reads as GitHub never reaches it.
        command.env("GIT_SSH_COMMAND", "false");
        let path = format!(
            "{}:{}",
            self.bin_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        command
            .current_dir(self.repo())
            .env("PATH", path)
            .env("GREENLIFT_STATE_DIR", &self.state)
            .env("GREENLIFT_CONFIG_DIR", self.root.join("config"))
            .env("GREENLIFT_DISK_FLOOR_GIB", "1")
            .env("GREENGATE_HOST_SLOTS", "4")
            .env("GREENHARNESS_SLOT_DIR", self.root.join("slots"))
            .env("FAKE_DIR", &self.out);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("greenlift runs")
    }

    fn drive(&self, extra: &[&str]) -> Output {
        let dir = self.map_dir();
        let mut args = vec!["drive", "p", "--dir", dir.to_str().expect("utf8")];
        args.extend_from_slice(extra);
        self.run(&args)
    }

    /// Waits until `count` launch results exist and their sessions ended.
    /// A launch's `.exit` file is created empty before its session starts:
    /// a session has ended only once its shell wrote the status into it.
    fn wait_for_results(&self, count: usize) {
        use greenlift_programme::programme::launch::record;
        let launches = record::launches_dir(&self.state);
        // The slowest of 5 full runs on 4 busy Linux CPUs waited 125 ms
        // (2026-12-31).
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let done = std::fs::read_dir(&launches)
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|path| path.extension().is_some_and(|x| x == "exit"))
                        .filter(|path| record::read_exit(path).is_some())
                        .count()
                })
                .unwrap_or(0);
            if done >= count {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the fake sessions did not end: {done} of {count} exit statuses written in {}",
                launches.display()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn runs(&self) -> String {
        std::fs::read_to_string(self.out.join("runs")).unwrap_or_default()
    }

    fn wait_for_runs(&self, lines: usize) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.runs().lines().count() < lines {
            assert!(Instant::now() < deadline, "no model run: {:?}", self.runs());
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Waits until `count` model runs wrote their exit status.
    fn wait_for_run_exits(&self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let ended = std::fs::read_dir(self.state.join("drive"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|dir| std::fs::read_dir(dir.path().join("runs")).ok())
                .flatten()
                .flatten()
                .filter(|file| {
                    file.path().extension().is_some_and(|x| x == "exit")
                        && std::fs::metadata(file.path()).is_ok_and(|meta| meta.len() > 0)
                })
                .count();
            if ended >= count {
                return;
            }
            assert!(Instant::now() < deadline, "the model runs did not end");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The model runs of ticket events, leaving out the drained map's.
    fn ticket_runs(&self) -> usize {
        self.runs()
            .lines()
            .filter(|line| !line.ends_with("drained"))
            .count()
    }

    fn held_lines(&self) -> usize {
        std::fs::read_to_string(self.state.join("orchestrator/events.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains("\"ticket_held\""))
            .count()
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_pass_launches_the_ready_tickets_and_leaves_the_blocked_one() {
    let world = World::new("launch");
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    for id in ["t1", "t2", "t3"] {
        assert!(stdout.contains(&format!("launched {id}")), "{stdout}");
    }
    assert!(!stdout.contains("t4"), "t4 is blocked: {stdout}");
    assert!(stdout.contains("pass: 3 launched"), "{stdout}"); // The digest's `launched` lines (t19).
    let pass_log = std::fs::read_dir(world.state.join("drive"))
        .expect("drive")
        .flatten()
        .map(|entry| entry.path().join("pass.log"))
        .find(|path| path.exists())
        .expect("pass.log");
    let log = std::fs::read_to_string(pass_log).expect("read");
    for id in ["t1", "t2", "t3"] {
        assert!(log.contains(&format!(" launched {id} ")), "{log}");
    }
}

/// A test pass never reaches the person's herdr: with `GREENLIFT_HERDR` unset,
/// a launch finds `herdr` on `PATH` (or `/usr/local/bin`) and opened viewer
/// panes, whose follower then read "no launch record" in the live session.
#[test]
fn a_pass_under_test_never_calls_herdr() {
    let world = World::new("noherdr");
    let called = world.root.join("herdr-called");
    let fake = world.bin_dir.join("herdr");
    shell_script(&fake, &format!("echo \"$@\" >> '{}'\n", called.display()));
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(stdout.contains("launched t1"), "{stdout}");
    assert!(
        !called.exists(),
        "a test launch called herdr: {}",
        std::fs::read_to_string(&called).unwrap_or_default()
    );
}

#[test]
fn the_stop_file_starts_nothing() {
    let world = World::new("stop");
    let mut orchestrator = world.greenlift();
    orchestrator.args(["orchestrator", "stop", "--reason", "test"]);
    assert!(orchestrator.output().expect("stop").status.success());
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(stdout.contains("idle: stopped"), "{stdout}");
    assert!(!stdout.contains("launched"), "{stdout}");
    assert!(
        !world.state.join("launches").exists()
            || std::fs::read_dir(world.state.join("launches"))
                .expect("dir")
                .next()
                .is_none()
    );
}

#[test]
fn a_pause_and_a_proposed_map_start_nothing() {
    let world = World::new("pause");
    let map = world.map_dir().join("map.md");
    let text_now = std::fs::read_to_string(&map).expect("map");
    std::fs::write(
        &map,
        text_now.replace(
            "approved = \"2026-12-06\"\n",
            "approved = \"2026-12-06\"\npause = { reason = \"wait\", until = \"2099-01-01\" }\n",
        ),
    )
    .expect("pause");
    git(&world.repo(), &["commit", "-q", "-am", "pause"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(stdout.contains("idle: paused"), "{stdout}");
    assert!(!stdout.contains("launched"), "{stdout}");
}

#[test]
fn a_second_pass_while_the_lock_is_held_does_nothing() {
    let world = World::new("lock");
    // Take the lock the way a pass does, then drive.
    let launches_probe = world.drive(&["--dry-run"]);
    assert!(launches_probe.status.success());
    let drive_dir = world.state.join("drive");
    let lock = std::fs::read_dir(&drive_dir)
        .expect("the first pass created the drive directory")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "lock"))
        .expect("a lock file");
    let held = greenlift_core::procs::LockFile::try_acquire_private(&lock)
        .expect("lock io")
        .expect("free");
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(stdout.contains("idle: busy"), "{stdout}");
    drop(held);
}

#[test]
fn reports_and_an_ended_session_become_one_model_run_each_and_only_once() {
    let world = World::new("events");
    let first = world.drive(&[]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    world.wait_for_results(3);
    // t1 reported DONE (still open on origin: nobody merged it), t2 ended
    // without a report, t3 reported HELD: three events, three runs.
    let second = world.drive(&[]);
    let stdout = text(&second.stdout);
    assert!(
        second.status.success(),
        "{stdout}\n{}",
        text(&second.stderr)
    );
    assert!(stdout.contains("event done t1 -> haiku"), "{stdout}");
    assert!(stdout.contains("event ended t2 -> opus"), "{stdout}");
    assert!(stdout.contains("event held t3 -> opus"), "{stdout}");
    world.wait_for_runs(3);
    let runs = world.runs();
    assert_eq!(
        runs.lines().filter(|l| l.starts_with("haiku")).count(),
        1,
        "{runs}"
    );
    assert_eq!(
        runs.lines().filter(|l| l.starts_with("opus")).count(),
        2,
        "{runs}"
    );
    // Later passes over the same launches start no further ticket run, and
    // the map reads as drained once the runs are over: the ended launches
    // stay on record without holding it open.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let stdout = text(&world.drive(&[]).stdout);
        for word in ["event done", "event ended", "event held"] {
            assert!(!stdout.contains(word), "{stdout}");
        }
        if stdout.contains("event drained") {
            break;
        }
        assert!(Instant::now() < deadline, "the map never read as drained");
        std::thread::sleep(Duration::from_millis(200));
    }
    world.wait_for_runs(4);
    assert_eq!(world.runs().lines().count(), 4, "{}", world.runs());
    // t1 (its DONE never merged here), t2 and t3 stay open after their
    // runs: each is recorded held once.
    world.wait_for_run_exits(4);
    let again = world.drive(&[]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert_eq!(world.held_lines(), 3, "{}", text(&again.stdout));
}

#[test]
fn a_pending_key_with_no_process_is_retried_once() {
    let world = World::new("pending");
    let first = world.drive(&[]);
    assert!(first.status.success());
    world.wait_for_results(3);
    // Seed a pending key for t1's launch by hand, as a crash would leave it.
    let launches = world.state.join("launches");
    let t1_session = std::fs::read_dir(&launches)
        .expect("launches")
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .find(|e| std::fs::read_to_string(e.path()).is_ok_and(|t| t.contains("DONE 11")))
        .map(|e| {
            e.path()
                .file_stem()
                .expect("stem")
                .to_string_lossy()
                .into_owned()
        })
        .expect("t1's result");
    let drive_dir = std::fs::read_dir(world.state.join("drive"))
        .expect("drive")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir())
        .expect("programme state dir");
    let store = serde_json::json!({"events": {
        t1_session.clone(): {
            "session": "00000000-0000-4000-8000-000000000001",
            "state": "pending", "kind": "done", "ticket": "t1",
            "started_at": 0, "pid": null, "process_start": null
        }
    }});
    std::fs::write(drive_dir.join("events.json"), store.to_string()).expect("seed");
    // The pass asks `pgrep` whether the seeded run lives, and reads no answer
    // within its 2 s budget as "running". A loaded runner's `pgrep` can miss
    // it, so this one answers "no match" for the seeded id itself.
    let real = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
        .map(|dir| dir.join("pgrep"))
        .find(|pgrep| pgrep.is_file())
        .expect("pgrep on PATH");
    world.script(
        "pgrep",
        &format!(
            "case \"$3\" in\n\
             00000000-0000-4000-8000-000000000001) : > \"$FAKE_DIR/asked-seeded\"; exit 1 ;;\n\
             esac\n\
             exec '{}' \"$@\"\n",
            real.display()
        ),
    );
    let out = world.drive(&[]);
    assert!(
        text(&out.stdout).contains("event done t1"),
        "{}",
        text(&out.stdout)
    );
    assert!(
        world.out.join("asked-seeded").exists(),
        "the stub answered for the seeded run"
    );
    world.wait_for_runs(1);
    let log = std::fs::read_to_string(drive_dir.join("pass.log")).expect("pass.log");
    assert!(
        log.contains(" done t1\n"),
        "the digest's closure line (t19): {log}"
    );
    let again = world.drive(&[]);
    assert!(
        !text(&again.stdout).contains("event done t1"),
        "{}",
        text(&again.stdout)
    );
    let store_json: Value = serde_json::from_str(
        &std::fs::read_to_string(drive_dir.join("events.json")).expect("store"),
    )
    .expect("json");
    assert_eq!(
        store_json["events"][&t1_session]["state"], "started",
        "{store_json}"
    );
}

#[test]
fn a_bad_model_override_refuses_naming_the_variable() {
    let world = World::new("model");
    let dir = world.map_dir();
    let mut command = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
    command.env("GREENLIFT_DRIVE_LARGE_MODEL", "not a model");
    let out = command.output().expect("runs");
    assert!(!out.status.success());
    assert!(
        text(&out.stderr).contains("GREENLIFT_DRIVE_LARGE_MODEL"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_drained_map_gets_one_closing_run_on_the_larger_model() {
    let world = World::new("drained");
    let dir = world.map_dir();
    for id in ["t1", "t2", "t3", "t4"] {
        let path = dir.join(format!("{id}.md"));
        let text = std::fs::read_to_string(&path).expect("ticket");
        std::fs::write(
            &path,
            text.replace("status = \"open\"", "status = \"closed\""),
        )
        .expect("close");
    }
    git(&world.repo(), &["commit", "-q", "-am", "close all"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(stdout.contains("event drained"), "{stdout}");
    world.wait_for_runs(1);
    assert!(
        world.runs().starts_with("opus\tdrained"),
        "{}",
        world.runs()
    );
    let again = world.drive(&[]);
    assert!(
        !text(&again.stdout).contains("event drained"),
        "{}",
        text(&again.stdout)
    );
}

#[test]
fn a_started_child_does_not_hold_the_drive_lock() {
    let world = World::new("child");
    let dir = world.map_dir();
    let mut slow = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
    slow.env("FAKE_SLEEP", "5");
    let first = slow.output().expect("runs");
    assert!(
        text(&first.stdout).contains("pass: 3 launched"),
        "{}",
        text(&first.stdout)
    );
    // The three sessions still sleep: the next pass takes the lock at once.
    let second = world.drive(&[]);
    let stdout = text(&second.stdout);
    assert!(second.status.success(), "{stdout}");
    assert!(!stdout.contains("busy"), "{stdout}");
    assert!(!stdout.contains("launched t"), "{stdout}");
}

/// A ticket's branch this host holds behind origin is caught up by the pass's
/// launch, and the pass relays the line.
#[test]
fn a_pass_relays_what_its_launch_caught_up() {
    let world = World::new("catchup");
    let repo = world.repo();
    let peer = world.root.join("peer");
    git(&repo, &["checkout", "-q", "-b", "prog/p/t1"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "begun"]);
    git(&repo, &["checkout", "-q", "main"]);
    git(&repo, &["push", "-q", "origin", "prog/p/t1"]);
    git(&world.root, &["clone", "-q", "origin.git", "peer"]);
    git(&peer, &["checkout", "-q", "prog/p/t1"]);
    git(&peer, &["commit", "-q", "--allow-empty", "-m", "peer"]);
    git(&peer, &["push", "-q", "origin", "prog/p/t1"]);
    let out = world.drive(&[]);
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("launched t1"), "{stdout}\n{stderr}");
    assert!(
        stdout.contains("greenlift: catch-up: alpha: fast-forwarded prog/p/t1"),
        "{stdout}\n{stderr}"
    );
}

#[test]
fn a_launch_that_fails_to_start_leaves_no_claim() {
    let world = World::new("nolaunch");
    let dir = world.map_dir();
    let mut broken = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
    broken.env("PATH", "/usr/bin:/bin");
    let first = broken.output().expect("runs");
    let stdout = text(&first.stdout);
    assert!(
        stdout.contains("failed t1"),
        "{stdout}\n{}",
        text(&first.stderr)
    );
    // Had a claim been left, the next pass would skip the ticket as held.
    let second = world.drive(&[]);
    let stdout = text(&second.stdout);
    for id in ["t1", "t2", "t3"] {
        assert!(stdout.contains(&format!("launched {id}")), "{stdout}");
    }
}

#[test]
fn the_done_report_of_a_closed_ticket_is_folded_once_and_frees_its_dependent() {
    let world = World::new("closed");
    let first = world.drive(&[]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    world.wait_for_results(3);
    // t1's session merged its own closure, as a real one does.
    let path = world.map_dir().join("t1.md");
    let open = std::fs::read_to_string(&path).expect("ticket");
    std::fs::write(
        &path,
        open.replace("status = \"open\"", "status = \"closed\""),
    )
    .expect("close");
    git(&world.repo(), &["commit", "-q", "-am", "close t1"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let second = world.drive(&[]);
    let stdout = text(&second.stdout);
    assert!(stdout.contains("launched t4"), "{stdout}");
    assert!(stdout.contains("event done t1 -> haiku"), "{stdout}");
    assert!(!stdout.contains("held t1"), "{stdout}");
    let third = world.drive(&[]);
    assert!(
        !text(&third.stdout).contains("event done t1"),
        "{}",
        text(&third.stdout)
    );
}

/// A world whose `t1` closed and whose next pass, with `env` set on its model
/// runs, starts the first fold run; answers with the fold event's key.
fn first_fold(tag: &str, env: (&str, &str)) -> (World, String) {
    let world = World::new(tag);
    let first = world.drive(&[]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    world.wait_for_results(3);
    let path = world.map_dir().join("t1.md");
    let open = std::fs::read_to_string(&path).expect("ticket");
    std::fs::write(
        &path,
        open.replace("status = \"open\"", "status = \"closed\""),
    )
    .expect("close");
    git(&world.repo(), &["commit", "-q", "-am", "close t1"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    fold_pass(&world, env);
    let events = store_of(&drive_state_dir(&world))["events"].clone();
    let key = events
        .as_object()
        .expect("events")
        .iter()
        .find(|(_, event)| event["kind"] == "done")
        .map(|(key, _)| key.clone())
        .expect("a done event");
    (world, key)
}

fn drive_state_dir(world: &World) -> PathBuf {
    std::fs::read_dir(world.state.join("drive"))
        .expect("drive")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.join("events.json").exists())
        .expect("programme state dir")
}

fn fold_pass(world: &World, (name, value): (&str, &str)) {
    let dir = world.map_dir();
    let out = world
        .command(&["drive", "p", "--dir", dir.to_str().expect("utf8")])
        .env(name, value)
        .output()
        .expect("greenlift runs");
    assert!(out.status.success(), "{}", text(&out.stderr));
}

/// Waits for the fold run of `key` to end and answers with its brief.
fn fold_brief(world: &World, key: &str) -> String {
    let state_dir = drive_state_dir(world);
    let session = store_of(&state_dir)["events"][key]["session"]
        .as_str()
        .expect("session")
        .to_string();
    let exit = state_dir.join("runs").join(format!("{session}.exit"));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !std::fs::metadata(&exit).is_ok_and(|meta| meta.len() > 0) {
        assert!(Instant::now() < deadline, "the fold run did not end");
        std::thread::sleep(Duration::from_millis(50));
    }
    std::fs::read_to_string(world.out.join(format!("brief-{session}"))).expect("brief")
}

/// Ages the fold run of `key` past its wait backoff.
fn past_backoff(world: &World, key: &str) {
    edit_store(world, |store| {
        store["events"][key]["started_at"] = (chrono::Utc::now().timestamp() - 2 * 86_400).into();
    });
}

const PENDING: (&str, &str) = ("FAKE_SAY", "HELD wait: PR 7 pending");

#[test]
fn a_fold_run_again_is_sent_to_its_branch_with_the_earlier_answer() {
    let (world, key) = first_fold("fold-resumes", PENDING);
    let branch = format!("prog/p/t1-{}-fold", &key[..8]);
    let first = fold_brief(&world, &key);
    assert!(first.contains(&branch), "{first}");
    assert!(!first.contains("An earlier run of this fold"), "{first}");
    past_backoff(&world, &key);
    fold_pass(&world, PENDING);
    let second = fold_brief(&world, &key);
    assert!(second.contains(&branch), "{second}");
    assert!(second.contains("An earlier run of this fold"), "{second}");
    assert!(
        second.contains("<<<\nHELD wait: PR 7 pending\n>>>"),
        "{second}"
    );
}

#[test]
fn an_older_answer_stays_reachable_when_a_newer_one_names_no_pr() {
    let (world, key) = first_fold("fold-older", PENDING);
    fold_brief(&world, &key);
    let state_dir = drive_state_dir(&world);
    let first_run = store_of(&state_dir)["events"][&key]["session"]
        .as_str()
        .expect("session")
        .to_string();
    past_backoff(&world, &key);
    fold_pass(&world, ("FAKE_SAY", "HELD wait: branch owned"));
    fold_brief(&world, &key);
    past_backoff(&world, &key);
    fold_pass(&world, PENDING);
    let third = fold_brief(&world, &key);
    assert!(
        third.contains("<<<\nHELD wait: branch owned\n>>>"),
        "{third}"
    );
    let older = state_dir.join("runs").join(format!("{first_run}.json"));
    assert!(
        third.contains(&format!("newest first: `{}`", older.display())),
        "{third}"
    );
}

#[test]
fn a_failed_fold_run_does_not_hide_the_answer_before_it() {
    let (world, key) = first_fold("fold-failed", PENDING);
    fold_brief(&world, &key);
    past_backoff(&world, &key);
    fold_pass(&world, ("FAKE_FAIL_RUNS", "1"));
    fold_brief(&world, &key);
    fold_pass(&world, PENDING);
    let third = fold_brief(&world, &key);
    assert!(
        third.contains("<<<\nHELD wait: PR 7 pending\n>>>"),
        "{third}"
    );
    assert!(!third.contains("rate limited"), "{third}");
}

#[test]
fn a_proposed_map_starts_nothing() {
    let world = World::new("proposed");
    let map = world.map_dir().join("map.md");
    let approved = std::fs::read_to_string(&map).expect("map");
    std::fs::write(
        &map,
        approved
            .replace("status = \"approved\"", "status = \"proposed\"")
            .replace("approved = \"2026-12-06\"\n", ""),
    )
    .expect("propose");
    git(&world.repo(), &["commit", "-q", "-am", "propose"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(stdout.contains("idle: map is proposed"), "{stdout}");
    assert!(!stdout.contains("launched t"), "{stdout}");
}

#[test]
fn a_failed_model_run_is_retried_then_given_up_once() {
    let world = World::new("retry");
    let dir = world.map_dir();
    for id in ["t1", "t2", "t3", "t4"] {
        let path = dir.join(format!("{id}.md"));
        let open = std::fs::read_to_string(&path).expect("ticket");
        std::fs::write(
            &path,
            open.replace("status = \"open\"", "status = \"closed\""),
        )
        .expect("close");
    }
    git(&world.repo(), &["commit", "-q", "-am", "close all"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let failing = |world: &World| {
        let dir = world.map_dir();
        let mut command = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
        command.env("FAKE_FAIL_RUNS", "1");
        command.output().expect("runs")
    };
    let first = failing(&world);
    assert!(
        text(&first.stdout).contains("event drained"),
        "{}",
        text(&first.stdout)
    );
    for attempt in 2..=3 {
        world.wait_for_run_exits(attempt - 1);
        let out = failing(&world);
        let stdout = text(&out.stdout);
        assert!(
            stdout.contains("the last run failed, starting another"),
            "{stdout}"
        );
    }
    world.wait_for_run_exits(3);
    let given_up = failing(&world);
    assert!(!given_up.status.success());
    assert!(
        text(&given_up.stdout).contains("3 runs failed"),
        "{}",
        text(&given_up.stdout)
    );
    let quiet = failing(&world);
    assert!(quiet.status.success(), "{}", text(&quiet.stdout));
    assert!(!text(&quiet.stdout).contains("runs failed"));
    assert_eq!(world.runs().lines().count(), 3, "{}", world.runs());
}

/// The programme's `events.json`, rewritten by `edit`.
fn edit_store(world: &World, edit: impl FnOnce(&mut Value)) {
    let dir = std::fs::read_dir(world.state.join("drive"))
        .expect("drive")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir())
        .expect("programme state dir");
    let path = dir.join("events.json");
    let mut store: Value = serde_json::from_str(
        &std::fs::read_to_string(&path).unwrap_or_else(|_| r#"{"events":{}}"#.to_string()),
    )
    .expect("store json");
    edit(&mut store);
    std::fs::write(&path, store.to_string()).expect("store");
}

#[test]
fn a_ticket_event_whose_runs_all_fail_is_reported_once() {
    let world = World::new("giveup");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let failing = |world: &World| {
        let dir = world.map_dir();
        let mut command = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
        command.env("FAKE_FAIL_RUNS", "1");
        command.output().expect("runs")
    };
    // Three events (t1 done, t2 ended, t3 held), three attempts each.
    for attempt in 1..=3 {
        let out = failing(&world);
        assert!(
            text(&out.stdout).contains("event "),
            "attempt {attempt}: {}",
            text(&out.stdout)
        );
        world.wait_for_run_exits(3 * attempt);
    }
    let given_up = failing(&world);
    let stdout = text(&given_up.stdout);
    assert!(!given_up.status.success(), "{stdout}");
    assert_eq!(stdout.matches("3 runs failed").count(), 3, "{stdout}");
    let quiet = failing(&world);
    assert!(
        !text(&quiet.stdout).contains("runs failed"),
        "{}",
        text(&quiet.stdout)
    );
    assert_eq!(world.ticket_runs(), 9, "{}", world.runs());
    // One pager line per given-up event, with its ticket (t19).
    let events =
        std::fs::read_to_string(world.state.join("orchestrator/events.jsonl")).unwrap_or_default();
    let given_up: Vec<serde_json::Value> = events
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|line: &serde_json::Value| line["kind"] == "session_given_up")
        .collect();
    assert_eq!(given_up.len(), 3, "{events}");
    assert!(given_up.iter().all(|line| line["source"] == "drive"
        && line["programme"] == "p"
        && line["reason"] == "3 event runs failed"));
}

#[test]
fn the_daily_cap_starts_no_run() {
    let world = World::new("cap");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    std::fs::create_dir_all(
        std::fs::read_dir(world.state.join("drive"))
            .expect("drive")
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_dir())
            .expect("programme state dir"),
    )
    .expect("dir");
    edit_store(&world, |store| {
        for index in 0..60 {
            store["events"][format!("seed-{index}")] = serde_json::json!({
                "session": format!("00000000-0000-4000-8000-{index:012}"),
                "state": "started", "kind": "drained", "ticket": null,
                "started_at": now, "pid": null, "process_start": null,
                "failed_said": true
            });
        }
    });
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(stdout.contains("over the run cap"), "{stdout}");
    assert!(!stdout.contains(" -> opus"), "{stdout}");
    assert!(!world.runs().contains("opus"), "{}", world.runs());
}

/// Seeds `count` started runs of `kind` that began now, so they fill a day's
/// allowance without a process behind them.
fn seed_runs(world: &World, kind: &str, count: usize) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    edit_store(world, |store| {
        for index in 0..count {
            store["events"][format!("seed-{kind}-{index}")] = serde_json::json!({
                "session": format!("00000000-0000-4000-8000-{index:012}"),
                "state": "started", "kind": kind, "ticket": null,
                "started_at": now, "pid": null, "process_start": null,
                "failed_said": true
            });
        }
    });
}

#[test]
fn a_pending_ended_event_over_the_cap_holds_back_every_launch() {
    let world = World::new("holdback");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let map_dir = world.map_dir();
    std::fs::write(map_dir.join("t5.md"), ticket("open", "", "Five")).expect("ticket");
    git(&world.repo(), &["add", "docs/programmes/p/t5.md"]);
    git(&world.repo(), &["commit", "-q", "-m", "t5"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    seed_runs(&world, "drained", 60);
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("held back launches: 2 ended/held ticket(s) wait for their event run"),
        "{stdout}"
    );
    assert!(!stdout.contains("launched t5"), "{stdout}");
    assert!(!stdout.contains("claimed t5"), "{stdout}");
}

/// The event-place tally reads machine.toml. A dry pass launches no ticket
/// session, so the tally is what says the parse error.
#[test]
fn the_event_place_tally_heads_every_line_of_a_machine_toml_error() {
    let world = World::new("headedtally");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    std::fs::write(world.root.join("config/machine.toml"), "not toml [").expect("machine.toml");
    let out = world.drive(&["--dry-run"]);
    let stderr = text(&out.stderr);
    assert!(out.status.success(), "{}\n{stderr}", text(&out.stdout));
    let message: Vec<&str> = stderr
        .lines()
        .skip_while(|line| !line.contains("machine.toml"))
        .collect();
    assert!(message.len() >= 2, "{stderr}");
    assert!(stderr.contains("not toml ["), "{stderr}");
    for line in stderr.lines() {
        assert!(line.starts_with("greenlift: "), "{line:?} in {stderr}");
    }
}

#[test]
fn the_queue_heads_every_line_of_an_unreadable_want_warning() {
    let mut world = World::new("headedqueue");
    world.state = world.root.join("st\nate");
    std::fs::create_dir_all(world.state.join("programme-wants")).expect("dir");
    std::fs::write(world.state.join("programme-wants/x-broken.json"), "{").expect("record");
    let out = world.drive(&["--dry-run"]);
    let stderr = text(&out.stderr);
    assert!(out.status.success(), "{}\n{stderr}", text(&out.stdout));
    let lines: Vec<&str> = stderr.lines().collect();
    let at = lines
        .iter()
        .position(|line| line.contains("unreadable want record"))
        .unwrap_or_else(|| panic!("no warning in {stderr}"));
    // The path's newline splits the warning before and after that line.
    assert!(at > 0 && at + 1 < lines.len(), "{stderr}");
    for line in &lines[at - 1..=at + 1] {
        assert!(
            line.starts_with("greenlift: warning: "),
            "{line:?} in {stderr}"
        );
    }
}

#[test]
fn done_runs_leave_the_judgement_allowance_and_ended_runs_go_first() {
    let world = World::new("kinds");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let dry = text(&world.drive(&["--dry-run"]).stdout);
    let at = |word: &str| {
        dry.find(&format!("would run {word} "))
            .unwrap_or_else(|| panic!("no {word} run in {dry}"))
    };
    assert!(at("ended") < at("held") && at("held") < at("done"), "{dry}");
    // More than the judgement allowance: a single shared cap would stop them.
    seed_runs(&world, "done", 65);
    let out = world.drive(&[]);
    assert!(out.status.success(), "{}", text(&out.stdout));
    world.wait_for_runs(3);
    let runs = world.runs();
    assert!(runs.contains("\tended"), "{runs}");
    assert!(runs.contains("\theld"), "{runs}");
}

#[test]
fn the_run_cap_line_is_said_once_per_event_a_day() {
    let world = World::new("capsay");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    seed_runs(&world, "drained", 60);
    let first = text(&world.drive(&[]).stdout);
    assert!(first.contains("over the run cap"), "{first}");
    let second = text(&world.drive(&[]).stdout);
    assert!(!second.contains("over the run cap"), "{second}");
}

#[test]
fn an_old_event_is_kept_while_its_launch_is_listed() {
    let world = World::new("keep");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    assert!(world.drive(&[]).status.success());
    world.wait_for_runs(3);
    world.wait_for_run_exits(3);
    // Age every event past the 7-day sweep: their launches are still listed.
    edit_store(&world, |store| {
        let events = store["events"].as_object_mut().expect("events");
        for entry in events.values_mut() {
            entry["started_at"] = serde_json::json!(0);
        }
    });
    // Two passes: the first sweeps (old keys go unless still listed), the
    // second would start the events again had their keys gone.
    for _ in 0..2 {
        let out = world.drive(&[]);
        let stdout = text(&out.stdout);
        for word in ["event done", "event ended", "event held"] {
            assert!(!stdout.contains(word), "{stdout}");
        }
    }
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(world.ticket_runs(), 3, "{}", world.runs());
}

#[test]
fn a_retry_whose_spawn_fails_keeps_its_count() {
    let world = World::new("respawn");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let dir = world.map_dir();
    let mut failing = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
    failing.env("FAKE_FAIL_RUNS", "1");
    assert!(failing.output().expect("runs").status.success());
    world.wait_for_run_exits(3);
    // No `claude` to spawn: every retry fails to start.
    let mut broken = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
    broken.env("PATH", "/usr/bin:/bin");
    let out = broken.output().expect("runs");
    assert!(
        text(&out.stdout).contains("failed event"),
        "{}",
        text(&out.stdout)
    );
    let store_dir = std::fs::read_dir(world.state.join("drive"))
        .expect("drive")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir())
        .expect("programme state dir");
    let store: Value = serde_json::from_str(
        &std::fs::read_to_string(store_dir.join("events.json")).expect("store"),
    )
    .expect("json");
    let events = store["events"].as_object().expect("events");
    let tickets: Vec<&Value> = events
        .values()
        .filter(|entry| !entry["ticket"].is_null())
        .collect();
    assert_eq!(tickets.len(), 3, "{store}");
    for entry in tickets {
        assert_eq!(entry["attempts"], 1, "{store}");
        assert_eq!(entry["state"], "started", "{store}");
    }
}

/// The session id of t1's launch, and the programme's state directory.
fn t1_launch(world: &World) -> (String, PathBuf) {
    let launches = world.state.join("launches");
    let session = std::fs::read_dir(&launches)
        .expect("launches")
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .find(|e| std::fs::read_to_string(e.path()).is_ok_and(|t| t.contains("DONE 11")))
        .map(|e| {
            e.path()
                .file_stem()
                .expect("stem")
                .to_string_lossy()
                .into_owned()
        })
        .expect("t1's result");
    let state_dir = std::fs::read_dir(world.state.join("drive"))
        .expect("drive")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir())
        .expect("programme state dir");
    (session, state_dir)
}

#[test]
fn a_pending_run_that_executed_is_marked_started_and_not_rerun() {
    let world = World::new("promote");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    let run = "00000000-0000-4000-8000-0000000000aa";
    let runs = state_dir.join("runs");
    std::fs::create_dir_all(&runs).expect("runs dir");
    std::fs::write(runs.join(format!("{run}.exit")), "0\n").expect("exit");
    std::fs::write(
        runs.join(format!("{run}.json")),
        format!(
            r#"{{"type":"result","is_error":false,"session_id":"{run}","result":"DONE none"}}"#
        ),
    )
    .expect("result");
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": run, "state": "pending", "kind": "done", "ticket": "t1",
            "started_at": 0, "pid": null, "process_start": null
        });
    });
    let out = world.drive(&[]);
    assert!(
        !text(&out.stdout).contains("event done t1"),
        "{}",
        text(&out.stdout)
    );
    let store: Value = serde_json::from_str(
        &std::fs::read_to_string(state_dir.join("events.json")).expect("store"),
    )
    .expect("json");
    assert_eq!(store["events"][&t1]["state"], "started", "{store}");
}

#[test]
fn a_pending_run_still_working_stays_pending_and_is_not_held() {
    let world = World::new("live");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    let run = "00000000-0000-4000-8000-0000000000cc";
    // A run the dead pass spawned: no pid recorded, its session in argv.
    let mut live = Command::new("sh")
        // A builtin that blocks on stdin: no grandchild outlives the kill,
        // and a panic closes the pipe, which ends the shell.
        .args(["-c", "read -r _; :", run])
        .stdin(Stdio::piped())
        .spawn()
        .expect("live run");
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": run, "state": "pending", "kind": "done", "ticket": "t1",
            "started_at": 0, "pid": null, "process_start": null
        });
    });
    let out = world.drive(&[]);
    let _ = live.kill();
    let _ = live.wait();
    let stdout = text(&out.stdout);
    assert!(!stdout.contains("event done t1"), "{stdout}");
    assert!(!stdout.contains("held t1"), "{stdout}");
    let t1_held = std::fs::read_to_string(world.state.join("orchestrator/events.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("\"ticket_held\"") && line.contains("\"ticket\":\"t1\""))
        .count();
    assert_eq!(t1_held, 0);
    let store: Value = serde_json::from_str(
        &std::fs::read_to_string(state_dir.join("events.json")).expect("store"),
    )
    .expect("json");
    assert_eq!(store["events"][&t1]["state"], "pending", "{store}");
    assert_eq!(store["events"][&t1]["emitted"], false, "{store}");
}

#[test]
fn a_pending_run_that_failed_is_retried_with_its_attempt_counted() {
    let world = World::new("pendfail");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    let run = "00000000-0000-4000-8000-0000000000dd";
    let runs = state_dir.join("runs");
    std::fs::create_dir_all(&runs).expect("runs dir");
    std::fs::write(runs.join(format!("{run}.exit")), "1\n").expect("exit");
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": run, "state": "pending", "kind": "done", "ticket": "t1",
            "started_at": 0, "pid": null, "process_start": null
        });
    });
    let out = world.drive(&[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let store: Value = serde_json::from_str(
        &std::fs::read_to_string(state_dir.join("events.json")).expect("store"),
    )
    .expect("json");
    let entry = &store["events"][&t1];
    assert_eq!(entry["attempts"], 2, "{store}");
    assert_eq!(entry["earlier"][0]["session"], run, "{store}");
    assert_ne!(entry["session"], run, "{store}");
}

#[test]
fn a_started_run_with_no_end_and_no_process_is_retried() {
    let world = World::new("noend");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    let lost = "00000000-0000-4000-8000-0000000000bb";
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": lost, "state": "started", "kind": "done", "ticket": "t1",
            "started_at": 0, "pid": null, "process_start": null
        });
    });
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("the last run failed, starting another"),
        "{stdout}"
    );
    let store: Value = serde_json::from_str(
        &std::fs::read_to_string(state_dir.join("events.json")).expect("store"),
    )
    .expect("json");
    assert_eq!(store["events"][&t1]["attempts"], 2, "{store}");
    assert_eq!(
        store["events"][&t1]["earlier"][0]["session"], lost,
        "{store}"
    );
}

const NET_RESULT: &str = r#"{"type":"result","is_error":true,"session_id":"S","terminal_reason":"api_error","result":"API Error: Connection refused (ECONNREFUSED)"}"#;

fn store_of(state_dir: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(state_dir.join("events.json")).expect("store"))
        .expect("json")
}

#[test]
fn a_held_ticket_is_released_by_rearm_held_and_its_refusals_name_the_way() {
    let world = World::new("rearm-held");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": "00000000-0000-4000-8000-0000000000ef", "state": "started",
            "kind": "held", "ticket": "t1", "started_at": 1000, "pid": null,
            "process_start": null, "attempts": 3, "failed_said": true, "emitted": true
        });
    });
    // --held needs --ticket, and refuses --all.
    let bare = world.run(&["rearm", "p", "--held"]);
    assert_eq!(bare.status.code(), Some(2), "{}", text(&bare.stderr));
    let all = world.run(&["rearm", "--all", "--held", "--ticket", "t1"]);
    assert_eq!(all.status.code(), Some(2), "{}", text(&all.stderr));
    // A ticket no held or ended event names: exit 2, stderr only, naming t1.
    let unknown = world.run(&["rearm", "p", "--held", "--ticket", "t9"]);
    assert_eq!(unknown.status.code(), Some(2), "{}", text(&unknown.stderr));
    assert!(
        text(&unknown.stdout).is_empty(),
        "{}",
        text(&unknown.stdout)
    );
    let err = text(&unknown.stderr);
    assert!(err.contains("no held or ended event for t9"), "{err}");
    assert!(err.lines().any(|line| line == "t1"), "{err}");
    assert!(
        err.contains("next: greenlift programme rearm p --held --ticket t1"),
        "{err}"
    );
    // A dry run writes nothing.
    let before = std::fs::read_to_string(state_dir.join("events.json")).expect("store");
    let dry = world.run(&["rearm", "p", "--held", "--ticket", "t1", "--dry-run"]);
    assert!(dry.status.success(), "{}", text(&dry.stderr));
    assert!(
        text(&dry.stdout).contains("would release t1"),
        "{}",
        text(&dry.stdout)
    );
    assert_eq!(
        std::fs::read_to_string(state_dir.join("events.json")).expect("store"),
        before
    );
    // A busy lock: exit 1, and the retry keeps --held --ticket.
    let lock = std::fs::read_dir(world.state.join("drive"))
        .expect("drive dir")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "lock"))
        .expect("a lock file");
    {
        let _held = greenlift_core::procs::LockFile::try_acquire_private(&lock)
            .expect("lock io")
            .expect("free");
        let busy = world.run(&["rearm", "p", "--held", "--ticket", "t1"]);
        assert_eq!(busy.status.code(), Some(1), "{}", text(&busy.stderr));
        assert!(
            text(&busy.stderr).contains("retry: greenlift programme rearm p --held --ticket t1"),
            "{}",
            text(&busy.stderr)
        );
    }
    // The release is written; a second one changes nothing.
    let done = world.run(&["rearm", "p", "--held", "--ticket", "t1", "--json"]);
    assert!(done.status.success(), "{}", text(&done.stderr));
    let env: Value = serde_json::from_str(&text(&done.stdout)).expect("one json envelope");
    assert_eq!(env["programmes"][0]["released"][0]["ticket"], "t1", "{env}");
    assert_eq!(
        env["programmes"][0]["released"][0]["state"], "next_pass",
        "{env}"
    );
    assert!(store_of(&state_dir)["released"]["t1"].is_i64());
    let again = world.run(&["rearm", "p", "--held", "--ticket", "t1"]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert!(
        text(&again.stdout).contains("already released t1"),
        "{}",
        text(&again.stdout)
    );
}

/// The session of the judgement run the store below says already ended.
const JUDGED: &str = "00000000-0000-4000-8000-0000000000f1";

/// A world after one pass: t1's launch is over, and its event was judged
/// `HELD person` and paged, so no pass runs it again. The key and the
/// programme's state directory.
fn held_t1(tag: &str) -> (World, String, PathBuf) {
    let world = World::new(tag);
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    // t1 reported `DONE`: make its report a hold.
    let result_file = world.state.join("launches").join(format!("{t1}.json"));
    let said = std::fs::read_to_string(&result_file).expect("result");
    std::fs::write(&result_file, said.replace("DONE 11", "HELD needs a look")).expect("result");
    let runs = state_dir.join("runs");
    std::fs::create_dir_all(&runs).expect("runs dir");
    std::fs::write(runs.join(format!("{JUDGED}.exit")), "0\n").expect("exit");
    std::fs::write(
        runs.join(format!("{JUDGED}.json")),
        format!(
            r#"{{"type":"result","is_error":false,"session_id":"{JUDGED}","result":"HELD person: x"}}"#
        ),
    )
    .expect("result");
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": JUDGED, "state": "started", "kind": "held", "ticket": "t1",
            "started_at": 1000, "pid": null, "process_start": null,
            "emitted": true, "waits": 4
        });
    });
    // One more pass gives back the claims of the ended launches.
    assert!(world.drive(&[]).status.success());
    (world, t1, state_dir)
}

fn rerun_t1(world: &World, extra: &[&str]) -> Output {
    let mut args = vec!["rearm", "p", "--rerun", "--ticket", "t1"];
    args.extend_from_slice(extra);
    world.run(&args)
}

#[test]
fn a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun() {
    let (world, t1, state_dir) = held_t1("rerun");
    // Held for good: the last pass left it alone.
    assert_eq!(store_of(&state_dir)["events"][&t1]["session"], JUDGED);
    let before = std::fs::read_to_string(state_dir.join("events.json")).expect("store");
    let dry = rerun_t1(&world, &["--dry-run"]);
    assert!(dry.status.success(), "{}", text(&dry.stderr));
    let said = text(&dry.stdout);
    assert!(said.contains(&format!("would re-arm {t1} (t1)")), "{said}");
    assert_eq!(
        std::fs::read_to_string(state_dir.join("events.json")).expect("store"),
        before
    );
    let done = rerun_t1(&world, &["--json"]);
    assert!(done.status.success(), "{}", text(&done.stderr));
    let env: Value = serde_json::from_str(&text(&done.stdout)).expect("one json envelope");
    assert_eq!(env["programmes"][0]["rearmed"][0]["event"], t1, "{env}");
    assert_eq!(env["programmes"][0]["rearmed"][0]["ticket"], "t1", "{env}");
    let again = rerun_t1(&world, &[]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    let said = text(&again.stdout);
    assert!(
        said.contains(&format!("already re-armed {t1} (t1)")),
        "{said}"
    );
    let preview = text(&world.drive(&["--dry-run"]).stdout);
    assert!(
        preview.contains(&format!("would run held {t1}")),
        "{preview}"
    );
    assert!(preview.contains("(re-armed)"), "{preview}");
    // A spawn that fails keeps the mark.
    let dir = world.map_dir();
    let mut broken = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
    broken.env("PATH", "/usr/bin:/bin");
    let failed = text(&broken.output().expect("runs").stdout);
    assert!(failed.contains("failed event"), "{failed}");
    assert_eq!(store_of(&state_dir)["events"][&t1]["rerun"], true);
    // The next pass runs the same event again, once, with a fresh entry. The
    // run waits at the gate: one that ended within the pass would be paged by
    // it, rightly.
    let gate = world.root.join("gate");
    let mut pass = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
    pass.env("FAKE_HELD_RUNS", "1").env("FAKE_GATE", &gate);
    let out = pass.output().expect("runs");
    let said = text(&out.stdout);
    assert!(
        said.contains(&format!("event held {t1}: re-armed, running it again")),
        "{said}"
    );
    let entry = store_of(&state_dir)["events"][&t1].clone();
    let session = entry["session"].as_str().expect("session").to_string();
    assert_ne!(session, JUDGED, "{entry}");
    assert_eq!(entry["earlier"][0]["session"], JUDGED, "{entry}");
    assert_eq!(entry["waits"], 0, "{entry}");
    assert!(entry.get("rerun").is_none(), "{entry}");
    let paged = || {
        std::fs::read_to_string(world.state.join("orchestrator/events.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains("\"ticket_held\"") && line.contains(&t1))
            .count()
    };
    let pages = paged();
    let exit = state_dir.join("runs").join(format!("{session}.exit"));
    let ended = || std::fs::read_to_string(&exit).unwrap_or_default();
    assert_eq!(ended(), "", "the rerun ended before FAKE_GATE opened");
    assert_eq!(pages, 0, "the page waits for the run to end");
    std::fs::write(&gate, "").expect("gate");
    let deadline = Instant::now() + Duration::from_secs(20);
    while ended().is_empty() {
        assert!(Instant::now() < deadline, "the rerun did not end");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(ended().trim(), "0", "the rerun gave up on FAKE_GATE");
    // Still held after it: paged once, and not run a third time.
    assert!(world.drive(&[]).status.success());
    assert_eq!(paged(), 1, "the pass after the run ended pages it");
    assert!(world.drive(&[]).status.success());
    assert_eq!(paged(), 1, "a later pass does not page it again");
    let entry = store_of(&state_dir)["events"][&t1].clone();
    assert_eq!(entry["session"], session.as_str(), "{entry}");
    assert_eq!(entry["emitted"], true, "{entry}");
}

#[test]
fn rearm_rerun_refuses_a_live_claim_a_pause_and_an_event_that_is_not_held() {
    let (world, t1, state_dir) = held_t1("rerun-refused");
    let path = state_dir.join("events.json");
    let read = || std::fs::read_to_string(&path).expect("store");
    let before = read();
    let refused = |out: &Output, code: i32, why: &str, next: &str| {
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{err}");
        assert!(text(&out.stdout).is_empty(), "{}", text(&out.stdout));
        assert!(err.contains(why), "{err}");
        assert!(err.contains("nothing re-armed"), "{err}");
        assert!(err.contains(next), "{err}");
    };
    let command = "greenlift programme rearm p --rerun --ticket t1";
    // An unknown ticket, and one whose newest event is not held.
    let unknown = world.run(&["rearm", "p", "--rerun", "--ticket", "t9"]);
    refused(
        &unknown,
        2,
        "no open ticket",
        "next: greenlift programme show",
    );
    let none = world.run(&["rearm", "p", "--rerun", "--ticket", "t4"]);
    refused(&none, 2, "no event for t4", &format!("next: {command}"));
    edit_store(&world, |store| {
        store["events"][&t1]["emitted"] = false.into()
    });
    let waiting = read();
    refused(&rerun_t1(&world, &[]), 2, "is not held", "next: ");
    assert_eq!(read(), waiting);
    std::fs::write(&path, &before).expect("store");
    // A hand claim on the tick's map names the command.
    let claim = world.run(&["claim", "p", "t1", "--session", "sess-hand"]);
    assert_eq!(claim.status.code(), Some(8), "{}", text(&claim.stderr));
    assert!(
        text(&claim.stderr).contains(&format!("next: {command}\n")),
        "{}",
        text(&claim.stderr)
    );
    // A busy lock.
    let lock = state_dir.with_extension("lock");
    assert!(lock.is_file(), "{}", lock.display());
    {
        let _held = greenlift_core::procs::LockFile::try_acquire_private(&lock)
            .expect("lock io")
            .expect("free");
        let busy = rerun_t1(&world, &[]);
        assert_eq!(busy.status.code(), Some(1), "{}", text(&busy.stderr));
        assert!(
            text(&busy.stderr).contains(&format!("retry: {command}")),
            "{}",
            text(&busy.stderr)
        );
    }
    // A live claim.
    let mut hold = world.command(&["claim", "p", "t1", "--session", "sess-live"]);
    hold.env("GREENLIFT_DRIVE_PASS", "1");
    let taken = hold.output().expect("runs");
    assert!(taken.status.success(), "{}", text(&taken.stderr));
    let once = format!("next: once that claim ends, {command}");
    refused(&rerun_t1(&world, &[]), 3, "is held by", &once);
    let freed = world.run(&["release", "p", "t1", "--session", "sess-live"]);
    assert!(freed.status.success(), "{}", text(&freed.stderr));
    // A paused map.
    let map = world.map_dir().join("map.md");
    let now = std::fs::read_to_string(&map).expect("map");
    std::fs::write(
        &map,
        now.replace(
            "approved = \"2026-12-06\"\n",
            "approved = \"2026-12-06\"\npause = { reason = \"wait\", until = \"2099-01-01\" }\n",
        ),
    )
    .expect("pause");
    git(&world.repo(), &["commit", "-q", "-am", "pause"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let once = format!("next: once the pause lifts, {command}");
    refused(&rerun_t1(&world, &[]), 8, "p is paused", &once);
    assert_eq!(read(), before);
}

#[test]
fn a_mark_whose_event_no_pass_makes_is_dropped_and_said() {
    let (world, _, state_dir) = held_t1("rerun-idle");
    edit_store(&world, |store| {
        store["events"]["gone"] = serde_json::json!({
            "session": JUDGED, "state": "started", "kind": "held", "ticket": "t2",
            "started_at": chrono::Utc::now().timestamp(), "pid": null,
            "process_start": null, "emitted": true, "rerun": true
        });
    });
    let said = "re-armed gone: no event to run, mark dropped";
    let dry = text(&world.drive(&["--dry-run"]).stdout);
    assert!(dry.contains(said), "{dry}");
    assert_eq!(store_of(&state_dir)["events"]["gone"]["rerun"], true);
    let out = text(&world.drive(&[]).stdout);
    assert!(out.contains(said), "{out}");
    let gone = &store_of(&state_dir)["events"]["gone"];
    assert_eq!(gone["session"], JUDGED, "{gone}");
    assert!(gone.get("rerun").is_none(), "{gone}");
}

/// A stranded event's own run may hold the ticket with a `held:` Handoff,
/// which makes no stranded event any more: the mark must still fire, and a
/// failed run of it must still be retried.
#[test]
fn a_stranded_event_held_by_its_handoff_is_judged_again_and_retried() {
    let (world, _, state_dir) = held_t1("rerun-stranded");
    let repo = world.repo();
    // t2's branch, idle for days; t2 itself says `held:` on main.
    git(&repo, &["checkout", "-q", "-b", "prog/p/t2"]);
    let commit = Command::new("git")
        .current_dir(&repo)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(["commit", "-q", "--allow-empty", "-m", "work"])
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
        .status()
        .expect("git runs");
    assert!(commit.success());
    let tip = Command::new("git")
        .current_dir(&repo)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("git runs");
    let key = format!("stranded:t2:{}", text(&tip.stdout).trim());
    git(&repo, &["push", "-q", "origin", "prog/p/t2"]);
    git(&repo, &["checkout", "-q", "main"]);
    let held = format!("{}\n## Handoff\n\nheld: waits\n", ticket("open", "", "Two"));
    std::fs::write(world.map_dir().join("t2.md"), held).expect("ticket");
    git(&repo, &["commit", "-q", "-am", "hold t2"]);
    git(&repo, &["push", "-q", "origin", "main"]);
    // t2's own launch is long over and off the record.
    let launches = world.state.join("launches");
    for file in std::fs::read_dir(&launches).expect("launches").flatten() {
        let record = std::fs::read_to_string(file.path()).unwrap_or_default();
        if record.contains("\"ticket\":\"t2\"") || record.contains("\"ticket\": \"t2\"") {
            std::fs::remove_file(file.path()).expect("removed");
        }
    }
    edit_store(&world, |store| {
        store["events"][&key] = serde_json::json!({
            "session": JUDGED, "state": "started", "kind": "ended", "ticket": "t2",
            "started_at": chrono::Utc::now().timestamp(), "pid": null,
            "process_start": null, "emitted": true
        });
    });
    let marked = world.run(&["rearm", "p", "--rerun", "--ticket", "t2"]);
    assert!(marked.status.success(), "{}", text(&marked.stderr));
    let dir = world.map_dir();
    let pass = |fake: &str| {
        let mut pass = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
        pass.env(fake, "1");
        text(&pass.output().expect("runs").stdout)
    };
    let ended = |session: &str| {
        let exit = state_dir.join("runs").join(format!("{session}.exit"));
        let deadline = Instant::now() + Duration::from_secs(20);
        while !std::fs::metadata(&exit).is_ok_and(|meta| meta.len() > 0) {
            assert!(Instant::now() < deadline, "the run did not end");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let session = || {
        store_of(&state_dir)["events"][&key]["session"]
            .as_str()
            .expect("session")
            .to_string()
    };
    let said = pass("FAKE_FAIL_RUNS");
    let first = session();
    assert_ne!(first, JUDGED, "{said}");
    ended(&first);
    // The failed run is retried, though the ticket still says `held:`.
    let said = pass("FAKE_HELD_RUNS");
    let second = session();
    assert_ne!(second, first, "{said}");
    ended(&second);
    // Held again and settled: no pass runs it a third time.
    assert!(world.drive(&[]).status.success());
    assert!(world.drive(&[]).status.success());
    let entry = store_of(&state_dir)["events"][&key].clone();
    assert_eq!(entry["session"], second.as_str(), "{entry}");
    assert_eq!(entry["emitted"], true, "{entry}");
}

#[test]
fn rearm_rerun_takes_a_ticket_by_its_word_pair_alone() {
    let world = World::new("rerun-pair");
    let stem = "calm-otter-read-the-lake";
    std::fs::write(
        world.map_dir().join(format!("{stem}.md")),
        ticket("open", "", "Read the lake"),
    )
    .expect("ticket");
    git(&world.repo(), &["add", "."]);
    git(&world.repo(), &["commit", "-q", "-m", "pair"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    // No event names it yet: the refusal shows the pair was resolved.
    let out = world.run(&["rearm", "p", "--rerun", "--ticket", "calm-otter"]);
    let err = text(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{err}");
    assert!(err.contains(&format!("no event for {stem} in p")), "{err}");
    assert!(
        err.contains("next: greenlift programme drive p --dry-run"),
        "{err}"
    );
}

#[test]
fn a_release_while_a_judgement_run_is_under_way_says_it_starts_after_that_run() {
    let world = World::new("rearm-held-run");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    let run = "00000000-0000-4000-8000-0000000000f0";
    let runs = state_dir.join("runs");
    std::fs::create_dir_all(&runs).expect("runs dir");
    std::fs::write(runs.join(format!("{run}.exit")), "0\n").expect("exit");
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": run, "state": "pending", "kind": "held", "ticket": "t1",
            "started_at": 1000, "pid": null, "process_start": null
        });
    });
    let out = world.run(&["rearm", "p", "--held", "--ticket", "t1", "--json"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let env: Value = serde_json::from_str(&text(&out.stdout)).expect("one json envelope");
    assert_eq!(
        env["programmes"][0]["released"][0]["state"], "after_run",
        "{env}"
    );
}

/// A released ticket parked on its pushed branch keeps its release while its
/// `due` is ahead, and the pass of that day starts it.
#[test]
fn a_released_parked_ticket_starts_on_its_due_date_not_before() {
    let (world, _, state_dir) = held_t1("release-due");
    let repo = world.repo();
    git(
        &repo,
        &["push", "-q", "origin", "main:refs/heads/prog/p/t1"],
    );
    let set_due = |due: &str| {
        let dated = ticket("open", "", "One").replace(
            "blocked_by = []\n",
            &format!("blocked_by = []\ndue = \"{due}\"\n"),
        );
        std::fs::write(world.map_dir().join("t1.md"), dated).expect("ticket");
        git(&repo, &["commit", "-q", "-am", "due"]);
        git(&repo, &["push", "-q", "origin", "main"]);
    };
    let t1_launches = || {
        std::fs::read_dir(world.state.join("launches"))
            .expect("launches")
            .flatten()
            .filter_map(|file| std::fs::read_to_string(file.path()).ok())
            .filter_map(|record| serde_json::from_str::<Value>(&record).ok())
            .filter(|record| record["ticket"] == "t1")
            .count()
    };
    assert_eq!(t1_launches(), 1);

    set_due("2999-01-01");
    let released = world.run(&["rearm", "p", "--held", "--ticket", "t1"]);
    assert!(released.status.success(), "{}", text(&released.stderr));
    let early = world.drive(&[]);
    assert!(early.status.success(), "{}", text(&early.stderr));
    assert_eq!(t1_launches(), 1, "{}", text(&early.stdout));
    assert!(store_of(&state_dir)["released"]["t1"].is_i64());
    let dry = text(&world.drive(&["--dry-run"]).stdout);
    assert!(
        dry.contains("released t1: waits until due 2999-01-01"),
        "{dry}"
    );
    assert!(!dry.contains("not startable"), "{dry}");

    set_due(&chrono::Local::now().date_naive().to_string());
    let on_the_day = world.drive(&[]);
    assert!(on_the_day.status.success(), "{}", text(&on_the_day.stderr));
    assert_eq!(t1_launches(), 2, "{}", text(&on_the_day.stdout));
    assert!(store_of(&state_dir)["released"].get("t1").is_none());
}

#[test]
fn a_given_up_event_is_rearmed_by_the_command_and_handled_on_the_next_pass() {
    let world = World::new("rearm");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    let run = "00000000-0000-4000-8000-0000000000ee";
    let runs = state_dir.join("runs");
    std::fs::create_dir_all(&runs).expect("runs dir");
    std::fs::write(runs.join(format!("{run}.exit")), "1\n").expect("exit");
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": run, "state": "started", "kind": "done", "ticket": "t1",
            "started_at": 1000, "pid": null, "process_start": null,
            "attempts": 3, "failed_said": true, "emitted": true, "network_retries": 5
        });
    });
    let stalled = world.drive(&[]);
    assert!(!text(&stalled.stdout).contains("starting another"));
    // A window and a ticket that miss it re-arm nothing.
    let miss = world.run(&["rearm", "p", "--from", "2030-01-01T00:00:00Z"]);
    assert!(
        text(&miss.stderr).contains("re-armed 0"),
        "{}",
        text(&miss.stderr)
    );
    let miss = world.run(&["rearm", "p", "--ticket", "t9"]);
    assert!(
        text(&miss.stderr).contains("re-armed 0"),
        "{}",
        text(&miss.stderr)
    );
    let bad = world.run(&["rearm", "p", "--from", "2026-12-12"]);
    assert_eq!(bad.status.code(), Some(2), "{}", text(&bad.stderr));
    assert_eq!(store_of(&state_dir)["events"][&t1]["attempts"], 3);
    // --dry-run lists it and writes nothing.
    let dry = world.run(&["rearm", "--all", "--dry-run"]);
    assert!(
        text(&dry.stdout).contains("would re-arm"),
        "{}",
        text(&dry.stdout)
    );
    assert_eq!(store_of(&state_dir)["events"][&t1]["attempts"], 3);
    // --json is one envelope. A dry run takes no lock, so one holding the
    // lock still lists the event; a real run skips that programme as busy.
    let lock = std::fs::read_dir(world.state.join("drive"))
        .expect("drive dir")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "lock"))
        .expect("a lock file");
    let held = greenlift_core::procs::LockFile::try_acquire_private(&lock)
        .expect("lock io")
        .expect("free");
    let before = std::fs::read_to_string(state_dir.join("events.json")).expect("store");
    let dry = world.run(&["rearm", "p", "--dry-run", "--json"]);
    assert!(dry.status.success(), "{}", text(&dry.stderr));
    let env: Value = serde_json::from_str(&text(&dry.stdout)).expect("one json envelope");
    assert_eq!(env["dry_run"], true, "{env}");
    assert_eq!(env["skipped"], serde_json::json!([]), "{env}");
    assert_eq!(
        env["programmes"][0]["rearmed"][0]["event"],
        t1.as_str(),
        "{env}"
    );
    assert_eq!(env["programmes"][0]["rearmed"][0]["ticket"], "t1", "{env}");
    assert_eq!(
        std::fs::read_to_string(state_dir.join("events.json")).expect("store"),
        before
    );
    let dry_text = world.run(&["rearm", "p", "--dry-run"]);
    assert!(dry_text.status.success(), "{}", text(&dry_text.stderr));
    assert!(
        text(&dry_text.stderr).contains("may be stale"),
        "{}",
        text(&dry_text.stderr)
    );
    let busy = world.run(&["rearm", "p", "--json"]);
    assert!(!busy.status.success(), "{}", text(&busy.stderr));
    let env: Value = serde_json::from_str(&text(&busy.stdout)).expect("one json envelope");
    assert_eq!(env["dry_run"], false, "{env}");
    assert_eq!(env["programmes"], serde_json::json!([]), "{env}");
    assert_eq!(env["skipped"][0]["reason"], "busy", "{env}");
    assert!(env["skipped"][0]["programme"].is_string(), "{env}");
    assert_eq!(
        std::fs::read_to_string(state_dir.join("events.json")).expect("store"),
        before
    );
    drop(held);
    let nothing = world.run(&["rearm", "p", "--ticket", "t9", "--json"]);
    assert!(nothing.status.success(), "{}", text(&nothing.stderr));
    let env: Value = serde_json::from_str(&text(&nothing.stdout)).expect("one json envelope");
    assert_eq!(
        env,
        serde_json::json!({"dry_run": false, "programmes": [], "skipped": []})
    );
    let applied = world.run(&["rearm", "p", "--ticket", "t1", "--json"]);
    assert!(applied.status.success(), "{}", text(&applied.stderr));
    let env: Value = serde_json::from_str(&text(&applied.stdout)).expect("one json envelope");
    assert_eq!(env["dry_run"], false, "{env}");
    assert_eq!(env["programmes"][0]["rearmed"][0]["ticket"], "t1", "{env}");
    assert_eq!(store_of(&state_dir)["events"][&t1]["attempts"], 0);
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": run, "state": "started", "kind": "done", "ticket": "t1",
            "started_at": 1000, "pid": null, "process_start": null,
            "attempts": 3, "failed_said": true, "emitted": true, "network_retries": 5
        });
    });
    let rearm = world.run(&["rearm", "p", "--ticket", "t1"]);
    let said = text(&rearm.stdout);
    assert!(rearm.status.success(), "{said}{}", text(&rearm.stderr));
    assert!(said.contains(&format!("re-armed {t1:?} (t1)")), "{said}");
    let store = store_of(&state_dir);
    assert_eq!(store["events"][&t1]["attempts"], 0, "{store}");
    assert_eq!(store["events"][&t1]["network_retries"], 0, "{store}");
    assert_eq!(store["events"][&t1]["failed_said"], false, "{store}");
    let by_name = world.run(&[
        "rearm",
        "--dry-run",
        state_dir.file_name().expect("name").to_str().expect("utf8"),
    ]);
    assert!(by_name.status.success(), "{}", text(&by_name.stderr));
    let nosuch = world.run(&["rearm", "nosuch"]);
    assert_eq!(nosuch.status.code(), Some(2), "{}", text(&nosuch.stderr));
    let before = world.ticket_runs();
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("the last run failed, starting another"),
        "{stdout}"
    );
    let store = store_of(&state_dir);
    assert_eq!(store["events"][&t1]["attempts"], 1, "{store}");
    assert_ne!(store["events"][&t1]["session"], run, "{store}");
    world.wait_for_runs(before + 1);
}

const DISK_RESULT: &str = r#"{"type":"result","is_error":true,"session_id":"@","result":"Error: ENOSPC: no space left on device, write"}"#;

/// A t1 event whose last run died of a dead network, on `attempts`.
fn net_dead_t1(world: &World, attempts: u32, retries: u32) -> (String, PathBuf) {
    let (t1, state_dir) = t1_launch(world);
    let run = "00000000-0000-4000-8000-0000000000ff";
    let runs = state_dir.join("runs");
    std::fs::create_dir_all(&runs).expect("runs dir");
    std::fs::write(runs.join(format!("{run}.exit")), "1\n").expect("exit");
    std::fs::write(
        runs.join(format!("{run}.json")),
        NET_RESULT.replace('S', run),
    )
    .expect("result");
    edit_store(world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": run, "state": "started", "kind": "done", "ticket": "t1",
            "started_at": 0, "pid": null, "process_start": null,
            "attempts": attempts, "network_retries": retries
        });
    });
    (t1, state_dir)
}

#[test]
fn a_launch_that_hits_a_dead_network_keeps_its_attempt_count() {
    let world = World::new("netdown");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = net_dead_t1(&world, 2, 0);
    let dir = world.map_dir();
    let down = |world: &World| {
        let mut command = world.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
        command.env("FAKE_NET_DOWN", "1");
        command.output().expect("runs")
    };
    let first = down(&world);
    assert!(
        text(&first.stdout).contains("starting another"),
        "{}",
        text(&first.stdout)
    );
    let store = store_of(&state_dir);
    assert_eq!(store["events"][&t1]["attempts"], 2, "{store}");
    assert_eq!(
        store["events"][&t1]["earlier"][0]["network"], true,
        "{store}"
    );
    assert_eq!(store["events"][&t1]["network_retries"], 1, "{store}");
    world.wait_for_run_exits(1);
    // The new run died of the network too: the next pass waits, says so once
    // and pages once.
    let second = down(&world);
    assert!(
        text(&second.stdout).contains("network down"),
        "{}",
        text(&second.stdout)
    );
    assert_eq!(store_of(&state_dir)["events"][&t1]["attempts"], 2);
    let third = down(&world);
    assert!(
        !text(&third.stdout).contains("network down"),
        "{}",
        text(&third.stdout)
    );
    let lines =
        std::fs::read_to_string(world.state.join("orchestrator/events.jsonl")).unwrap_or_default();
    assert_eq!(lines.matches("\"network_down\"").count(), 1, "{lines}");
}

#[test]
fn a_run_that_dies_of_a_full_disk_keeps_its_attempt_count() {
    let world = World::new("diskfull");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    let run = "00000000-0000-4000-8000-0000000000fe";
    let runs = state_dir.join("runs");
    std::fs::create_dir_all(&runs).expect("runs dir");
    std::fs::write(runs.join(format!("{run}.exit")), "1\n").expect("exit");
    std::fs::write(
        runs.join(format!("{run}.json")),
        DISK_RESULT.replace('@', run),
    )
    .expect("result");
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": run, "state": "started", "kind": "done", "ticket": "t1",
            "started_at": 0, "pid": null, "process_start": null,
            "attempts": 2, "network_retries": 0
        });
    });
    let out = world.drive(&[]);
    assert!(
        text(&out.stdout).contains("starting another"),
        "{}",
        text(&out.stdout)
    );
    let store = store_of(&state_dir);
    assert_eq!(store["events"][&t1]["attempts"], 2, "{store}");
    assert_eq!(
        store["events"][&t1]["earlier"][0]["network"], true,
        "{store}"
    );
}

#[test]
fn a_disk_full_hold_is_recorded_once_as_disk_low_and_spends_nothing() {
    let world = World::new("diskhold");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    let run = "00000000-0000-4000-8000-0000000000fc";
    let runs = state_dir.join("runs");
    std::fs::create_dir_all(&runs).expect("runs dir");
    std::fs::write(runs.join(format!("{run}.exit")), "1\n").expect("exit");
    // No result: the run's stderr alone names the full disk.
    std::fs::write(
        runs.join(format!("{run}.err")),
        "write: No space left on device\n",
    )
    .expect("err");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": run, "state": "started", "kind": "done", "ticket": "t1",
            "started_at": now, "pid": null, "process_start": null,
            "attempts": 2, "network_retries": 0
        });
    });
    for _ in 0..2 {
        let out = world.drive(&[]);
        assert!(out.status.success(), "{}", text(&out.stderr));
    }
    let store = store_of(&state_dir);
    assert_eq!(store["events"][&t1]["attempts"], 2, "{store}");
    assert_eq!(store["events"][&t1]["session"], run, "{store}");
    let lines =
        std::fs::read_to_string(world.state.join("orchestrator/events.jsonl")).unwrap_or_default();
    assert_eq!(lines.matches("\"disk_full\"").count(), 1, "{lines}");
    assert!(lines.contains("\"cause\":\"disk_low\""), "{lines}");
}

#[test]
fn a_run_that_fails_for_another_cause_still_spends_its_attempt() {
    let world = World::new("otherfail");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    let run = "00000000-0000-4000-8000-0000000000fd";
    let runs = state_dir.join("runs");
    std::fs::create_dir_all(&runs).expect("runs dir");
    std::fs::write(runs.join(format!("{run}.exit")), "1\n").expect("exit");
    std::fs::write(
        runs.join(format!("{run}.json")),
        r#"{"type":"result","is_error":true,"session_id":"S","result":"rate limited"}"#
            .replace('S', run),
    )
    .expect("result");
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": run, "state": "started", "kind": "done", "ticket": "t1",
            "started_at": 0, "pid": null, "process_start": null,
            "attempts": 1, "network_retries": 0
        });
    });
    let out = world.drive(&[]);
    assert!(
        text(&out.stdout).contains("starting another"),
        "{}",
        text(&out.stdout)
    );
    let store = store_of(&state_dir);
    assert_eq!(store["events"][&t1]["attempts"], 2, "{store}");
    assert!(
        store["events"][&t1]["earlier"][0].get("network").is_none(),
        "{store}"
    );
}

#[test]
fn the_free_dead_network_runs_end_at_the_ceiling() {
    let world = World::new("netceiling");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = net_dead_t1(&world, 1, 24);
    let out = world.drive(&[]);
    assert!(
        text(&out.stdout).contains("starting another"),
        "{}",
        text(&out.stdout)
    );
    let store = store_of(&state_dir);
    assert_eq!(store["events"][&t1]["attempts"], 2, "{store}");
    assert_eq!(store["events"][&t1]["network_retries"], 24, "{store}");
    assert!(
        store["events"][&t1]["earlier"][0].get("network").is_none(),
        "{store}"
    );
}

#[test]
fn a_rearmed_event_whose_last_run_died_of_the_network_stays_free() {
    let world = World::new("rearmnet");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = net_dead_t1(&world, 3, 0);
    edit_store(&world, |store| {
        store["events"][&t1]["failed_said"] = serde_json::json!(true);
        store["events"][&t1]["started_at"] = serde_json::json!(1000);
    });
    let rearm = world.run(&["rearm", "p", "--ticket", "t1"]);
    assert!(rearm.status.success(), "{}", text(&rearm.stderr));
    assert_eq!(store_of(&state_dir)["events"][&t1]["attempts"], 0);
    let out = world.drive(&[]);
    assert!(
        text(&out.stdout).contains("starting another"),
        "{}",
        text(&out.stdout)
    );
    let store = store_of(&state_dir);
    assert_eq!(store["events"][&t1]["attempts"], 0, "{store}");
    assert_eq!(store["events"][&t1]["network_retries"], 1, "{store}");
}

/// Commits the map with `charter_tickets = <n>` after its `approved` line.
fn set_charter(world: &World, charter: &str) {
    let map = world.map_dir().join("map.md");
    let now = std::fs::read_to_string(&map).expect("map");
    let base = now
        .lines()
        .filter(|line| !line.starts_with("charter_tickets"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(
        &map,
        base.replace(
            "approved = \"2026-12-06\"\n",
            &format!("approved = \"2026-12-06\"\ncharter_tickets = {charter}\n"),
        ) + "\n",
    )
    .expect("charter");
    git(&world.repo(), &["commit", "-q", "-am", "charter"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
}

fn tripwire_lines(world: &World) -> usize {
    std::fs::read_to_string(world.state.join("orchestrator/events.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("\"scope_tripwire\""))
        .count()
}

#[test]
fn a_map_past_twice_its_charter_starts_nothing_and_says_so_once() {
    let world = World::new("tripwire");
    set_charter(&world, "1"); // 4 ticket files > 2 x 1
    for _ in 0..2 {
        let out = world.drive(&[]);
        let stdout = text(&out.stdout);
        assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
        assert!(!stdout.contains("launched"), "{stdout}");
        assert!(
            stdout.contains("idle: scope tripwire: 4 tickets > 2 x charter_tickets 1"),
            "{stdout}"
        );
    }
    assert_eq!(tripwire_lines(&world), 1, "one event over two passes");
    // Raising the key lifts it: the next pass launches and drops the marker.
    set_charter(&world, "2"); // 4 == 2 x 2, the boundary
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(stdout.contains("launched t1"), "{stdout}");
    assert_eq!(tripwire_lines(&world), 1, "no new event");
    set_charter(&world, "1");
    world.drive(&[]);
    assert_eq!(tripwire_lines(&world), 2, "a fresh trip says so again");
}

#[test]
fn a_dry_run_on_a_tripped_map_says_so_and_writes_nothing() {
    let world = World::new("tripdry");
    set_charter(&world, "1");
    let out = world.drive(&["--dry-run"]);
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("idle: scope tripwire: 4 tickets"),
        "{stdout}"
    );
    assert_eq!(tripwire_lines(&world), 0);
    let markers = std::fs::read_dir(world.state.join("drive"))
        .map(|dir| {
            dir.flatten()
                .filter(|entry| entry.path().join("scope_tripwire").exists())
                .count()
        })
        .unwrap_or(0);
    assert_eq!(markers, 0, "a dry run leaves no marker");
}

#[test]
fn a_map_without_charter_tickets_has_no_tripwire() {
    let world = World::new("nocharter");
    let out = world.drive(&[]);
    assert!(text(&out.stdout).contains("launched t1"));
    assert_eq!(tripwire_lines(&world), 0);
}

const STANDING: &str = "+++\nstatus = \"standing\"\n";

/// One programme of a world: its slug, its map's front matter lines, and its
/// open tickets with theirs.
type MapFixture<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);

impl World {
    /// Replaces the programmes with `maps`, on origin too.
    fn set_maps(&self, maps: &[MapFixture<'_>]) {
        let programmes = self.repo().join("docs/programmes");
        std::fs::remove_dir_all(&programmes).expect("clear");
        let body = MAP.split_once("+++\n# Demo").expect("front matter").1;
        for (slug, front, tickets) in maps {
            let dir = programmes.join(slug);
            std::fs::create_dir_all(&dir).expect("programme dir");
            std::fs::write(dir.join("map.md"), format!("{front}+++\n# Demo{body}")).expect("map");
            for (id, more) in *tickets {
                let text = ticket("open", "", id).replacen(
                    "status = \"open\"\n",
                    &format!("status = \"open\"\n{more}"),
                    1,
                );
                std::fs::write(dir.join(format!("{id}.md")), text).expect("ticket");
            }
        }
        git(&self.repo(), &["add", "-A"]);
        git(&self.repo(), &["commit", "-q", "-m", "maps"]);
        git(&self.repo(), &["push", "-q", "origin", "main"]);
        git(&self.repo(), &["fetch", "-q", "origin"]);
    }

    /// `drive --all` over every map of the world, on 3 host slots.
    fn drive_all(&self, extra: &[&str]) -> Output {
        self.command(&[
            "drive",
            "--all",
            "--root",
            self.root.to_str().expect("utf8"),
        ])
        .args(extra)
        .env("GREENGATE_HOST_SLOTS", "3")
        .output()
        .expect("greenlift runs")
    }
}

const APPROVED: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-06\"\n";

fn launched_lines(stdout: &str) -> Vec<&str> {
    stdout
        .lines()
        .filter(|line| line.contains(": launched "))
        .collect()
}

#[test]
fn two_maps_share_one_cap_and_a_second_pass_starts_nothing() {
    let world = World::new("host-cap");
    // The sessions must outlive both passes: they wait for the release file,
    // or for the scratch directory to go, 10 minutes at most.
    let release = world.root.join("release");
    let fake = format!(
        "tries=0\nwhile [ -d '{}' ] && [ ! -e '{}' ] && [ \"$tries\" -lt 3000 ]; do\n  tries=$((tries + 1))\n  sleep 0.2\ndone\n",
        world.root.display(),
        release.display()
    );
    shell_script(&world.bin_dir.join("claude"), &fake);
    let four: &[(&str, &str)] = &[("t5", ""), ("t6", ""), ("t7", ""), ("t8", "")];
    world.set_maps(&[("p", APPROVED, four), ("q", APPROVED, four)]);
    let out = world.drive_all(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert_eq!(launched_lines(&stdout).len(), 5, "{stdout}");
    let out = world.drive_all(&[]);
    let stdout = text(&out.stdout);
    assert_eq!(launched_lines(&stdout).len(), 0, "{stdout}");
    assert!(stdout.contains("host full (5 of 5)"), "{stdout}");
    let out = world
        .command(&[
            "capacity",
            "--dir",
            world.map_dir().to_str().expect("utf8"),
            "--json",
        ])
        .env("GREENGATE_HOST_SLOTS", "3")
        .output()
        .expect("greenlift runs");
    let answer: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(answer["host"]["sessions"], 5, "{answer}");
    assert_eq!(answer["host"]["cap"], 5, "{answer}");
    std::fs::write(&release, "").expect("release the sessions");
}

#[test]
fn a_dry_drive_orders_the_lanes_across_maps_and_json_stays_one_document() {
    let world = World::new("host-lanes");
    let factory_map = format!("{STANDING}lane = \"factory\"\n");
    world.set_maps(&[
        ("p", APPROVED, &[("t5", ""), ("t6", "lane = \"factory\"\n")]),
        (
            "q",
            &factory_map,
            &[("t7", ""), ("t8", "lane = \"normal\"\n")],
        ),
    ]);
    let out = world.drive_all(&["--dry-run"]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    let order: Vec<&str> = stdout
        .lines()
        .filter_map(|line| line.split_once("would launch "))
        .map(|(_, start)| start)
        .collect();
    assert_eq!(order.len(), 4, "{stdout}");
    let mut factory = order[..2].to_vec();
    factory.sort_unstable();
    assert_eq!(factory, ["t6 (factory)", "t7 (factory)"], "{stdout}");
    assert_eq!(order[2..], ["t5 (approved)", "t8 (standing)"], "{stdout}");
    let out = world.drive_all(&["--dry-run", "--json"]);
    let maps: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
    let starts: usize = maps
        .as_array()
        .expect("maps")
        .iter()
        .map(|map| map["starts"].as_array().expect("starts").len())
        .sum();
    assert_eq!(starts, 4, "{maps}");
    assert_eq!(maps[0]["waiting"], Value::Null, "{maps}");
}

#[test]
fn a_bad_map_lane_is_said_on_every_pass_and_the_map_still_starts() {
    let world = World::new("host-badlane");
    let bad = format!("{APPROVED}lane = \"fast\"\n");
    world.set_maps(&[("p", &bad, &[("t5", "")])]);
    let out = world.drive_all(&["--dry-run"]);
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("lane must be \"factory\" or \"normal\", got \"fast\""),
        "{stderr}"
    );
    assert!(text(&out.stdout).contains("would launch t5 (approved)"));
}

impl World {
    /// `drive --all` with one place for event runs: one host slot and no
    /// session headroom.
    fn drive_all_one_place(&self, extra: &[&str]) -> Output {
        self.command(&[
            "drive",
            "--all",
            "--root",
            self.root.to_str().expect("utf8"),
        ])
        .args(extra)
        .env("GREENGATE_HOST_SLOTS", "1")
        .env("GREENLIFT_DRIVE_SESSION_HEADROOM", "0")
        .output()
        .expect("greenlift runs")
    }

    /// The runs recorded for events in every programme's store.
    fn event_entries(&self) -> usize {
        std::fs::read_dir(self.state.join("drive"))
            .expect("drive")
            .flatten()
            .filter_map(|dir| std::fs::read_to_string(dir.path().join("events.json")).ok())
            .map(|text| {
                let store: Value = serde_json::from_str(&text).expect("json");
                store["events"].as_object().map_or(0, |events| events.len())
            })
            .sum()
    }
}

#[test]
fn live_runs_at_the_cap_in_another_maps_store_start_no_event_run() {
    let world = World::new("host-full");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    std::fs::write(world.map_dir().join("t5.md"), ticket("open", "", "Five")).expect("ticket");
    git(&world.repo(), &["add", "docs/programmes/p/t5.md"]);
    git(&world.repo(), &["commit", "-q", "-m", "t5"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    let other = world.state.join("drive/other-map");
    std::fs::create_dir_all(&other).expect("dir");
    // This test's own process stands for a run that lives.
    let live = serde_json::json!({"events": {"k": {
        "session": "00000000-0000-4000-8000-000000000001",
        "state": "started", "kind": "ended", "ticket": null,
        "started_at": now, "pid": std::process::id(), "process_start": null,
    }}});
    std::fs::write(other.join("events.json"), live.to_string()).expect("seed");
    let dir = world.map_dir();
    let out = world
        .command(&["drive", "p", "--dir", dir.to_str().expect("utf8")])
        .env("GREENGATE_HOST_SLOTS", "1")
        .env("GREENLIFT_DRIVE_SESSION_HEADROOM", "0")
        .output()
        .expect("greenlift runs");
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    let held = "held back 3 event runs: 1 of 1 event run places taken; the next pass retries";
    let summary = stdout.lines().last().unwrap_or_default();
    assert!(summary.contains(held), "{stdout}");
    assert!(!stdout.contains("launched t5"), "{stdout}");
    assert_eq!(world.event_entries(), 1, "only the seeded run: {stdout}");
    assert_eq!(world.runs(), "", "{stdout}");
    // With room again, the pending events start.
    std::fs::remove_dir_all(&other).expect("end the other run");
    let out = world.drive(&[]);
    assert!(out.status.success(), "{}", text(&out.stdout));
    world.wait_for_runs(3);
}

#[test]
fn two_maps_share_one_event_place_in_a_real_and_a_dry_pass() {
    let world = World::new("one-place");
    world.set_maps(&[
        ("p", APPROVED, &[("t2", "")]),
        ("q", APPROVED, &[("t6", "")]),
    ]);
    assert!(world.drive_all(&[]).status.success());
    world.wait_for_results(2);
    world.set_maps(&[
        ("p", APPROVED, &[("t2", ""), ("t9", "")]),
        ("q", APPROVED, &[("t6", ""), ("t10", "")]),
    ]);
    let held = "q: held back 1 event run: 1 of 1 event run places taken; the next pass retries";
    let dry = text(&world.drive_all_one_place(&["--dry-run"]).stdout);
    assert_eq!(dry.matches("would run ended ").count(), 1, "{dry}");
    assert!(dry.contains(held), "{dry}");
    let waits = "q: held back launches: 1 ended/held ticket(s) wait for their event run";
    assert!(dry.contains(waits), "{dry}");
    assert!(!dry.contains("would launch t10"), "{dry}");
    let out = world.drive_all_one_place(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(stdout.contains(held), "{stdout}");
    assert!(stdout.contains(waits), "{stdout}");
    assert!(!stdout.contains("launched t10"), "{stdout}");
    world.wait_for_runs(1);
    assert_eq!(world.event_entries(), 1, "{stdout}");
}

#[test]
fn a_done_run_does_not_take_the_place_a_later_maps_ended_event_reserved() {
    let world = World::new("reserved");
    world.set_maps(&[
        ("p", APPROVED, &[("t1", "")]),
        ("q", APPROVED, &[("t6", "")]),
    ]);
    assert!(world.drive_all(&[]).status.success());
    world.wait_for_results(2);
    let out = world.drive_all_one_place(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(
        stdout.contains("p: held back 1 event run: 1 of 1 event run places taken"),
        "{stdout}"
    );
    world.wait_for_runs(1);
    let runs = world.runs();
    assert!(runs.ends_with("\tended\n"), "{runs}: {stdout}");
    assert_eq!(world.event_entries(), 1, "{stdout}");
}

/// Seeds `count` ticket sessions of each map that ended with no report, as
/// launch records, and answers their session ids.
fn seed_ended_sessions(world: &World, slugs: &[&str], count: usize) -> Vec<String> {
    use greenlift_programme::programme::claim::repo_key;
    use greenlift_programme::programme::launch::record;
    let common = std::fs::canonicalize(world.repo().join(".git")).expect("git dir");
    let launched_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    let launched_at = i64::try_from(launched_at).expect("time") - 60;
    let launches = record::launches_dir(&world.state);
    let mut sessions = Vec::new();
    for (map, slug) in slugs.iter().enumerate() {
        for ticket in 1..=count {
            let session = format!("00000000-0000-4000-8000-0000000{map:02}{ticket:03}");
            record::write(
                &launches,
                &record::LaunchRecord {
                    version: record::RECORD_VERSION,
                    repo: "alpha".into(),
                    repo_key: repo_key(&common),
                    slug: (*slug).into(),
                    ticket: format!("t{ticket}"),
                    session: session.clone(),
                    driver: "seed".into(),
                    // A pid with a start token that is not its own reads
                    // as gone, with no process scan.
                    pid: Some(std::process::id()),
                    started: Some("gone".into()),
                    launcher_pid: None,
                    launched_at,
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
            .expect("launch record");
            sessions.push(session);
        }
    }
    sessions
}

impl World {
    /// The events of ended sessions that have a run; a map with no such event
    /// left also gets a `drained` run, which shares the cap.
    fn ended_events_run(&self) -> Vec<String> {
        self.event_runs_recorded()
            .into_iter()
            .filter(|(_, run)| run["kind"] == "ended")
            .map(|(event, _)| event)
            .collect()
    }

    /// Every event run recorded in every programme's store.
    fn event_runs_recorded(&self) -> Vec<(String, Value)> {
        std::fs::read_dir(self.state.join("drive"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|dir| std::fs::read_to_string(dir.path().join("events.json")).ok())
            .flat_map(|text| {
                let store: Value = serde_json::from_str(&text).expect("json");
                store["events"].as_object().cloned().unwrap_or_default()
            })
            .collect()
    }

    /// Waits until every recorded event run wrote its exit status and its
    /// process is gone, so the next pass counts none of them as live.
    fn wait_for_runs_gone(&self) {
        let recorded = self.event_runs_recorded();
        self.wait_for_run_exits(recorded.len());
        let deadline = Instant::now() + Duration::from_secs(20);
        while recorded.iter().any(|(_, run)| {
            run["pid"].as_u64().is_some_and(|pid| {
                greenlift_core::procs::same_process(
                    u32::try_from(pid).expect("pid"),
                    run["process_start"].as_str(),
                )
            })
        }) {
            assert!(Instant::now() < deadline, "the model runs did not exit");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// A `drive --all` pass on 3 host slots, so a cap of 5 event runs, whose
    /// runs wait for the file `gate`.
    fn gated_pass(&self, gate: &Path) -> String {
        let out = self
            .command(&[
                "drive",
                "--all",
                "--root",
                self.root.to_str().expect("utf8"),
            ])
            .env("GREENGATE_HOST_SLOTS", "3")
            .env("FAKE_GATE", gate)
            .output()
            .expect("greenlift runs");
        let stdout = text(&out.stdout);
        assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
        stdout
    }
}

#[test]
fn a_backlog_left_by_a_stop_drains_under_the_event_run_cap() {
    let world = World::new("backlog");
    let slugs = ["p1", "p2", "p3", "p4", "p5"];
    let tickets: &[(&str, &str)] = &[("t1", ""), ("t2", ""), ("t3", ""), ("t4", ""), ("t5", "")];
    let maps: Vec<MapFixture<'_>> = slugs.map(|slug| (slug, APPROVED, tickets)).to_vec();
    world.set_maps(&maps);
    let sessions = seed_ended_sessions(&world, &slugs, tickets.len());
    let gate = world.root.join("gate");

    let orchestrator = |args: &[&str]| {
        let out = world
            .greenlift()
            .arg("orchestrator")
            .args(args)
            // `start` measures the spend: never of the person's transcripts.
            .env("HOME", &world.root)
            .output()
            .expect("greenlift runs");
        assert!(out.status.success(), "{}", text(&out.stderr));
    };
    orchestrator(&["stop", "--reason", "test"]);
    let stopped = world.gated_pass(&gate);
    assert!(world.event_runs_recorded().is_empty(), "{stopped}");

    orchestrator(&["start"]);
    let first = world.gated_pass(&gate);
    assert_eq!(world.event_runs_recorded().len(), 5, "{first}");
    world.wait_for_runs(5);
    let viewer = world
        .greenlift()
        .args(["slots", "--once"])
        .env("GREENGATE_HOST_SLOTS", "3")
        .output()
        .expect("greenlift runs");
    let frame = text(&viewer.stdout);
    assert!(frame.contains("event runs: 5 of 5 running"), "{frame}");
    let second = world.gated_pass(&gate);
    assert_eq!(world.event_runs_recorded().len(), 5, "{second}");

    std::fs::write(&gate, "").expect("let the runs go");
    let mut passes = 0;
    while world.ended_events_run().len() < sessions.len() {
        passes += 1;
        assert!(passes <= 10, "events still waiting after 10 passes");
        world.wait_for_runs_gone();
        let ended = world.ended_events_run().len();
        let all = world.event_runs_recorded().len();
        let stdout = world.gated_pass(&gate);
        assert!(world.ended_events_run().len() > ended, "{stdout}");
        let started = world.event_runs_recorded().len() - all;
        assert!(started <= 5, "{started} started: {stdout}");
    }
    world.wait_for_runs_gone();

    for (event, run) in world.event_runs_recorded() {
        assert_eq!(run["attempts"], 1, "{event}: {run}");
    }
    let mut handled = world.ended_events_run();
    handled.sort();
    assert_eq!(handled, sessions, "one run for each event");
    world.wait_for_runs(world.event_runs_recorded().len());
    assert_eq!(world.ticket_runs(), 25, "{}", world.runs());
}

/// The launch records of the sessions a relaunch or a walk started, past the
/// seeded ones, as `(slug, ticket, session)`.
fn started_sessions(world: &World) -> Vec<(String, String, String)> {
    use greenlift_programme::programme::launch::record;
    std::fs::read_dir(record::launches_dir(&world.state))
        .expect("launches")
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(|record| record["driver"].is_string() && record["driver"] != "seed")
        .map(|record| {
            let field = |name: &str| record[name].as_str().expect("field").to_string();
            (field("slug"), field("ticket"), field("session"))
        })
        .collect()
}

fn live_claims(world: &World) -> u32 {
    let store = greenlift_programme::programme::claim::Store::in_state_dir(&world.state);
    store
        .live_work_claims(chrono::Utc::now().timestamp(), &Default::default())
        .expect("claims")
}

/// The `ticket sessions` row of `slots --once` on a host of 3 slots.
fn slots_ticket_sessions(world: &World) -> String {
    let out = world
        .greenlift()
        .args(["slots", "--once"])
        .env("GREENGATE_HOST_SLOTS", "3")
        .output()
        .expect("greenlift runs");
    let frame = text(&out.stdout);
    frame
        .lines()
        .find(|line| line.starts_with("ticket sessions"))
        .unwrap_or_else(|| panic!("{frame}\n{}", text(&out.stderr)))
        .to_string()
}

/// The `ticket` rows `programme holders` lists.
fn ticket_holders(world: &World) -> usize {
    let out = world
        .command(&["holders", "--json"])
        .output()
        .expect("greenlift runs");
    let listed: Value = serde_json::from_slice(&out.stdout).expect("holders json");
    listed["holds"]
        .as_array()
        .expect("holds")
        .iter()
        .filter(|hold| hold["kind"] == "ticket")
        .count()
}

#[test]
fn a_backlog_of_relaunches_stays_under_the_session_cap() {
    let world = World::new("relaunch-backlog");
    let slugs = ["p1", "p2", "p3", "p4", "p5"];
    let tickets: &[(&str, &str)] = &[("t1", ""), ("t2", ""), ("t3", ""), ("t4", ""), ("t5", "")];
    let maps: Vec<MapFixture<'_>> = slugs.map(|slug| (slug, APPROVED, tickets)).to_vec();
    world.set_maps(&maps);
    seed_ended_sessions(&world, &slugs, tickets.len());
    let orchestrator = |args: &[&str]| {
        let out = world
            .greenlift()
            .arg("orchestrator")
            .args(args)
            // `start` measures the spend: never of the person's transcripts.
            .env("HOME", &world.root)
            .output()
            .expect("greenlift runs");
        assert!(out.status.success(), "{}", text(&out.stderr));
    };
    let pass = || {
        let out = world
            .command(&[
                "drive",
                "--all",
                "--root",
                world.root.to_str().expect("utf8"),
            ])
            .env("GREENGATE_HOST_SLOTS", "3")
            .env("FAKE_RELAUNCH", BIN)
            .env("FAKE_TICKETS", "1")
            .output()
            .expect("greenlift runs");
        let stdout = text(&out.stdout);
        assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
        stdout
    };
    orchestrator(&["stop", "--reason", "test"]);
    let stopped = pass();
    assert!(world.event_runs_recorded().is_empty(), "{stopped}");
    assert_eq!(live_claims(&world), 0, "{stopped}");
    orchestrator(&["start"]);
    let mut ended = std::collections::BTreeSet::new();
    let mut released = Vec::new();
    let mut passes = 0;
    while ended.len() < 25 {
        passes += 1;
        assert!(passes <= 40, "{} of 25 after 40 passes", ended.len());
        let stdout = pass();
        released.extend(
            stdout
                .lines()
                .filter(|line| line.contains(": no host place; starts when one is free"))
                .map(str::to_string),
        );
        assert!(live_claims(&world) <= 5, "{stdout}");
        world.wait_for_runs_gone();
        assert!(live_claims(&world) <= 5, "{stdout}");
        if passes == 1 {
            assert_eq!(
                slots_ticket_sessions(&world),
                "ticket sessions: 5 of 5 running"
            );
            assert_eq!(ticket_holders(&world), 5);
        }
        // The second pass sees a full host; from then on the running
        // sessions finish and close their tickets after every pass.
        if passes < 2 {
            continue;
        }
        let running: Vec<_> = started_sessions(&world)
            .into_iter()
            .filter(|(_, _, session)| !ended.contains(session))
            .collect();
        for (slug, id, _) in &running {
            let path = world.repo().join(format!("docs/programmes/{slug}/{id}.md"));
            let open = std::fs::read_to_string(&path).expect("ticket");
            std::fs::write(
                &path,
                open.replace("status = \"open\"", "status = \"closed\""),
            )
            .expect("close");
        }
        if running.is_empty() {
            continue;
        }
        git(&world.repo(), &["commit", "-q", "-am", "close"]);
        git(&world.repo(), &["push", "-q", "origin", "main"]);
        git(&world.repo(), &["fetch", "-q", "origin"]);
        for (_, _, session) in running {
            std::fs::write(world.out.join(format!("end-{session}")), "").expect("end");
            ended.insert(session);
        }
        let launches = world.state.join("launches");
        let deadline = Instant::now() + Duration::from_secs(20);
        while ended.iter().any(|session| {
            !std::fs::metadata(launches.join(format!("{session}.exit")))
                .is_ok_and(|meta| meta.len() > 0)
        }) {
            assert!(Instant::now() < deadline, "the sessions did not end");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let started = started_sessions(&world);
    let tickets_started: std::collections::BTreeSet<_> =
        started.iter().map(|(slug, id, _)| (slug, id)).collect();
    assert_eq!((started.len(), tickets_started.len()), (25, 25));
    let event_runs: Vec<_> = world
        .event_runs_recorded()
        .into_iter()
        .filter(|(_, run)| run["kind"] == "ended")
        .collect();
    assert_eq!(event_runs.len(), 25, "one run for each ticket");
    for (event, run) in &event_runs {
        assert_eq!(run["attempts"], 1, "{event}: {run}");
        assert!(
            run["earlier"].as_array().is_none_or(Vec::is_empty),
            "{event}: {run}"
        );
        assert_eq!(run["waits"].as_u64().unwrap_or(0), 0, "{event}: {run}");
    }
    // A line starts with its programme, then names the ticket: no ticket was
    // released twice. The second pass sees a full host, so its five event
    // runs at least were refused.
    let pairs: std::collections::BTreeSet<_> = released.iter().collect();
    assert_eq!(pairs.len(), released.len(), "{released:?}");
    assert!(released.len() >= 5, "{released:?}");
    let marked = event_runs
        .iter()
        .filter(|(_, run)| run["place_released"] == true)
        .count();
    assert_eq!(marked, released.len(), "{released:?}");
}

/// The run that answered for t2's stranded branch.
const REFUSED: &str = "00000000-0000-4000-8000-0000000000f2";

/// A world where t2's branch is parked and the event run for it has answered
/// `answer`: the programme's state directory and the event's key.
fn refused_stranded(tag: &str, t2: &str, answer: &str, waits: u32) -> (World, PathBuf, String) {
    let (world, _, state_dir) = held_t1(tag);
    let repo = world.repo();
    git(&repo, &["checkout", "-q", "-b", "prog/p/t2"]);
    // Idle for days: the pass reads the branch as parked.
    let commit = git_command(&repo)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(["-c", "commit.gpgsign=false"])
        .args(["commit", "-q", "--allow-empty", "-m", "work"])
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
        .status()
        .expect("git runs");
    assert!(commit.success());
    let tip = git_command(&repo)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("git runs");
    let key = format!("stranded:t2:{}", text(&tip.stdout).trim());
    git(&repo, &["push", "-q", "origin", "prog/p/t2"]);
    git(&repo, &["checkout", "-q", "main"]);
    std::fs::write(world.map_dir().join("t2.md"), t2).expect("ticket");
    git(&repo, &["commit", "-q", "--allow-empty", "-am", "t2"]);
    git(&repo, &["push", "-q", "origin", "main"]);
    for file in std::fs::read_dir(world.state.join("launches"))
        .expect("launches")
        .flatten()
    {
        let record = std::fs::read_to_string(file.path()).unwrap_or_default();
        if record.contains("\"ticket\":\"t2\"") || record.contains("\"ticket\": \"t2\"") {
            std::fs::remove_file(file.path()).expect("removed");
        }
    }
    let runs = state_dir.join("runs");
    std::fs::write(runs.join(format!("{REFUSED}.exit")), "0\n").expect("exit");
    let result = serde_json::json!({
        "type": "result", "is_error": false, "session_id": REFUSED, "result": answer,
    });
    std::fs::write(runs.join(format!("{REFUSED}.json")), result.to_string()).expect("result");
    edit_store(&world, |store| {
        store["events"][&key] = serde_json::json!({
            "session": REFUSED, "state": "started", "kind": "ended", "ticket": "t2",
            "started_at": chrono::Utc::now().timestamp(), "pid": null,
            "process_start": null, "waits": waits
        });
    });
    (world, state_dir, key)
}

/// The `ticket_held` pages of the event `key`.
fn pages_of(world: &World, key: &str) -> usize {
    std::fs::read_to_string(world.state.join("orchestrator/events.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("\"ticket_held\"") && line.contains(key))
        .count()
}

const RELEASE_LINE: &str = "released t2: no host place; starts when one is free";

#[test]
fn a_refused_stranded_ticket_is_released_and_launched_once() {
    let (world, state_dir, key) = refused_stranded(
        "refused-stranded",
        &ticket("open", "", "Two"),
        "full\nHELD wait: no host place",
        0,
    );
    let mut said = String::new();
    for _ in 0..4 {
        let out = world.drive(&[]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        let stdout = text(&out.stdout);
        // A session this pass started ends before the next pass reads it.
        if let Some(line) = stdout.lines().find(|line| line.starts_with("launched t2 ")) {
            let session = line.split_whitespace().nth(2).expect("session");
            let exit = world.state.join("launches").join(format!("{session}.exit"));
            let deadline = Instant::now() + Duration::from_secs(20);
            while !std::fs::metadata(&exit).is_ok_and(|meta| meta.len() > 0) {
                assert!(Instant::now() < deadline, "the session did not end");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        said.push_str(&stdout);
    }
    assert_eq!(said.matches(RELEASE_LINE).count(), 1, "{said}");
    assert_eq!(said.matches("launched t2").count(), 1, "{said}");
    // The new session's own end made an event.
    assert_eq!(said.matches("event ended t2").count(), 1, "{said}");
    let entry = store_of(&state_dir)["events"][&key].clone();
    assert_eq!(entry["session"], REFUSED, "{entry}");
    assert_eq!(entry["place_released"], true, "{entry}");
}

#[test]
fn a_launch_after_the_refused_run_clears_its_release() {
    use greenlift_programme::programme::claim::repo_key;
    use greenlift_programme::programme::launch::record;
    let (world, state_dir, key) = refused_stranded(
        "refused-then-launched",
        &ticket("open", "", "Two"),
        "HELD wait: no host place",
        0,
    );
    let now = chrono::Utc::now().timestamp();
    edit_store(&world, |store| {
        store["events"][&key]["started_at"] = (now - 100).into();
    });
    let session = "00000000-0000-4000-8000-0000000000f3";
    let launches = record::launches_dir(&world.state);
    let common = std::fs::canonicalize(world.repo().join(".git")).expect("git dir");
    record::write(
        &launches,
        &record::LaunchRecord {
            version: record::RECORD_VERSION,
            repo: "alpha".into(),
            repo_key: repo_key(&common),
            slug: "p".into(),
            ticket: "t2".into(),
            session: session.into(),
            driver: "seed".into(),
            pid: Some(std::process::id()),
            started: Some("gone".into()),
            launcher_pid: None,
            launched_at: now - 50,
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
    .expect("launch record");
    let result = serde_json::json!({
        "type": "result", "is_error": false, "session_id": session,
        "result": "stuck\nHELD needs a secret",
    });
    std::fs::write(record::result_path(&launches, session), result.to_string()).expect("result");
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(stdout.contains("event held t2"), "{stdout}");
    let store = store_of(&state_dir);
    assert!(store["released"]["t2"].is_null(), "{store}");
}

#[test]
fn a_done_entry_answering_no_host_place_keeps_the_ordinary_backoff() {
    let (world, state_dir, key) = refused_stranded(
        "refused-done",
        &ticket("open", "", "Two"),
        "HELD wait: no host place",
        0,
    );
    edit_store(&world, |store| {
        store["events"][&key]["kind"] = "done".into();
        store["events"][&key]["started_at"] = (chrono::Utc::now().timestamp() - 2 * 86_400).into();
    });
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!stdout.contains(RELEASE_LINE), "{stdout}");
    let store = store_of(&state_dir);
    assert!(store["released"]["t2"].is_null(), "{store}");
    let entry = &store["events"][&key];
    assert!(entry["place_released"].is_null(), "{entry}");
    // The wait's own re-run.
    assert_eq!(entry["waits"], 1, "{entry}");
}

#[test]
fn a_released_ticket_that_cannot_start_yet_is_not_paged() {
    let due = ticket("open", "", "Two").replacen(
        "status = \"open\"\n",
        "status = \"open\"\ndue = \"2999-01-01\"\n",
        1,
    );
    let (world, _, key) = refused_stranded("refused-due", &due, "HELD wait: no host place", 5);
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(stdout.contains(RELEASE_LINE), "{stdout}");
    assert!(!stdout.contains("launched t2"), "{stdout}");
    assert_eq!(pages_of(&world, &key), 0, "{stdout}");
}

#[test]
fn a_wait_worded_otherwise_keeps_the_ordinary_backoff() {
    let (world, state_dir, key) = refused_stranded(
        "refused-otherwise",
        &ticket("open", "", "Two"),
        "HELD wait: no host placement",
        0,
    );
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(!stdout.contains("released t2"), "{stdout}");
    assert!(!stdout.contains("launched t2"), "{stdout}");
    assert_eq!(pages_of(&world, &key), 0, "{stdout}");
    let store = store_of(&state_dir);
    assert_eq!(store["events"][&key]["session"], REFUSED, "{store}");
    assert!(store["released"]["t2"].is_null(), "{store}");
}

// t70: a signal ends a read probe at once; a claim runs to its end.

/// A `git` that hangs, 60 s at most, until the file `let-go`: when its
/// parent's arguments match the shell pattern `FAKE_HANG`, or when its own
/// match `FAKE_HANG_SELF` while a file matches the glob `FAKE_HANG_LOCKS`.
/// It logs every parent's arguments, and writes its pid before it hangs. A git
/// whose arguments match the pattern in the file `mark` leaves the file
/// `marked`, after that choice: a later git can hang on it. With
/// `FAKE_HANG_ASKED` set to a drive's `events.json`, the `remote get-url
/// origin` made once a ship ask rewrote its `last_asked` of 0 hangs.
const HANGING_GIT: &str = r#"args=$(ps -ww -o args= -p "$PPID")
printf '%s\n' "$args" >> "$FAKE_DIR/parents"
hang=
case "$args" in
  $FAKE_HANG) hang=1 ;;
esac
if [ -n "$FAKE_HANG_SELF" ]; then
  case "$*" in
    $FAKE_HANG_SELF)
      for lock in $FAKE_HANG_LOCKS; do
        [ -e "$lock" ] && hang=1
      done ;;
  esac
fi
if [ -n "$FAKE_HANG_ASKED" ] && [ "$*" = "remote get-url origin" ]; then
  grep -q '"last_asked": *0[,}]' "$FAKE_HANG_ASKED" || hang=1
fi
if [ -f "$FAKE_DIR/mark" ]; then
  case "$*" in
    $(cat "$FAKE_DIR/mark")) : > "$FAKE_DIR/marked" ;;
  esac
fi
case "$hang" in
  1)
    [ -n "$FAKE_HANG_IGNORE_TERM" ] && trap '' TERM
    echo $$ >> "$FAKE_DIR/hung"
    tries=0
    while [ ! -e "$FAKE_DIR/let-go" ] && [ -d "$FAKE_DIR" ] && [ "$tries" -lt 600 ]; do
      tries=$((tries + 1))
      sleep 0.1
    done
    ;;
esac
exec "$REAL_GIT" "$@"
"#;

/// A greenlift run that hangs under [`HANGING_GIT`]. Dropping it kills the
/// hung `git`s, which outlive the probe that started them (t69).
struct Held {
    child: std::process::Child,
    out: PathBuf,
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.child.kill(); // already exited: nothing to stop
        let _ = self.child.wait(); // already reaped: nothing to wait for
        for pid in std::fs::read_to_string(self.out.join("hung"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.parse::<i32>().ok())
        {
            // SAFETY: `kill` takes plain integers and touches no memory.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
}

impl Held {
    fn signal(&self, signal: libc::c_int) {
        let pid = i32::try_from(self.child.id()).expect("pid");
        // SAFETY: `kill` takes plain integers and touches no memory.
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0, "the signal is sent");
    }

    /// The exit code, once it ends within `limit`.
    fn exit_code(&mut self, limit: Duration) -> Option<i32> {
        self.ended(limit).code()
    }

    /// How it ended, once it ends within `limit`.
    fn ended(&mut self, limit: Duration) -> std::process::ExitStatus {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(status) = self.child.try_wait().expect("wait") {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "still running after {limit:?}: {}",
                self.said()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Its stdout and stderr.
    fn said(&self) -> String {
        ["stdout", "stderr"]
            .map(|name| std::fs::read_to_string(self.out.join(name)).unwrap_or_default())
            .concat()
    }
}

impl World {
    /// Starts `programme <args>` with [`HANGING_GIT`] on `PATH` and both
    /// signals at their default (a background run inherits SIGINT ignored),
    /// and waits for a `git` to hang under `pattern`.
    fn held(&self, args: &[&str], pattern: &str, sweep_script: &Path) -> Held {
        self.held_on(args, pattern, None, sweep_script)
    }

    /// [`World::held`], or with `own` (`FAKE_HANG_SELF`, `FAKE_HANG_LOCKS`)
    /// a `git` that hangs on its own arguments while a lock file exists.
    fn held_on(
        &self,
        args: &[&str],
        pattern: &str,
        own: Option<(&str, &str)>,
        sweep_script: &Path,
    ) -> Held {
        self.held_under(args, pattern, own, sweep_script, &[])
    }

    /// [`World::held_on`] with `envs` set over the world's own.
    fn held_under(
        &self,
        args: &[&str],
        pattern: &str,
        own: Option<(&str, &str)>,
        sweep_script: &Path,
        envs: &[(&str, &str)],
    ) -> Held {
        let command = self.hanging(args, pattern, own, sweep_script, envs);
        self.await_hang(command, pattern)
    }

    /// The command [`World::held_under`] starts, its output in files under
    /// `out`, for a test that redirects a stream before it starts.
    fn hanging(
        &self,
        args: &[&str],
        pattern: &str,
        own: Option<(&str, &str)>,
        sweep_script: &Path,
        envs: &[(&str, &str)],
    ) -> Command {
        use std::os::unix::process::CommandExt;
        let real = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
            .map(|dir| dir.join("git"))
            .find(|git| git.is_file())
            .expect("git on PATH");
        let fake = self.bin_dir.join("git");
        shell_script(&fake, HANGING_GIT);
        let file = |name: &str| std::fs::File::create(self.out.join(name)).expect("output");
        let mut command = self.command(args);
        command
            .env("HOME", &self.root)
            .env("REAL_GIT", real)
            .env("FAKE_HANG", pattern)
            .env("FAKE_HANG_SELF", own.map_or("", |(own, _)| own))
            .env("FAKE_HANG_LOCKS", own.map_or("", |(_, locks)| locks))
            .env("GREENLIFT_SWEEP_SCRIPT", sweep_script)
            .envs(envs.iter().copied())
            .stdin(Stdio::null())
            .stdout(file("stdout"))
            .stderr(file("stderr"));
        // SAFETY: `signal` is async-signal-safe, and nothing else runs
        // between the fork and the exec.
        unsafe {
            command.pre_exec(|| {
                libc::signal(libc::SIGINT, libc::SIG_DFL);
                libc::signal(libc::SIGTERM, libc::SIG_DFL);
                Ok(())
            });
        }
        command
    }

    /// Starts `command` and waits for a `git` to hang. A run that ends first
    /// fails the test with its status.
    fn await_hang(&self, mut command: Command, pattern: &str) -> Held {
        let mut held = Held {
            child: command.spawn().expect("greenlift runs"),
            out: self.out.clone(),
        };
        let deadline = Instant::now() + Duration::from_secs(60);
        while std::fs::metadata(self.out.join("hung")).map_or(true, |meta| meta.len() == 0) {
            let ended = held.child.try_wait().expect("wait");
            assert!(
                ended.is_none() && Instant::now() < deadline,
                "no git hung under {pattern} ({ended:?}): {}\n{}",
                held.said(),
                self.parents()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        held
    }

    /// The arguments of every process that ran the fake `git`.
    fn parents(&self) -> String {
        std::fs::read_to_string(self.out.join("parents")).unwrap_or_default()
    }

    fn pass_logs(&self) -> String {
        std::fs::read_dir(self.state.join("drive"))
            .expect("drive")
            .flatten()
            .filter_map(|entry| std::fs::read_to_string(entry.path().join("pass.log")).ok())
            .collect()
    }

    fn launch_files(&self) -> usize {
        std::fs::read_dir(self.state.join("launches")).map_or(0, |entries| entries.count())
    }
}

/// What a signalled tick waits on: one of the pass's probes, or a git read
/// the pass makes in its own process (t60).
#[derive(Clone, Copy, PartialEq)]
enum Hung {
    Probe(&'static str),
    OwnRead,
}

/// `programme tick` signalled while the first map's `hung` read hangs.
fn a_signalled_tick_leaves(hung: Hung, signal: libc::c_int, code: i32) {
    let name = match hung {
        Hung::Probe(probe) => probe,
        Hung::OwnRead => "own-read",
    };
    let world = World::new(&format!("sig-{name}"));
    world.set_maps(&[
        ("p", APPROVED, &[("t5", "")]),
        ("q", APPROVED, &[("t6", "")]),
    ]);
    let root = world.root.to_str().expect("utf8").to_string();
    let no_sweep = world.root.join("no-sweep.py");
    let tick = ["tick", "--root", root.as_str()];
    // p's branch heads, read by p's pass: its drive lock exists only then.
    let locks = format!("{}/drive/*-p.lock", world.state.display());
    let mut held = match hung {
        Hung::Probe(probe) => world.held(&tick, &format!("*programme {probe} *"), &no_sweep),
        Hung::OwnRead => world.held_on(
            &tick,
            "",
            Some(("*for-each-ref*refs/heads/prog/p/*", &locks)),
            &no_sweep,
        ),
    };
    let signalled = Instant::now();
    held.signal(signal);
    assert_eq!(held.exit_code(Duration::from_secs(10)), Some(code));
    assert!(signalled.elapsed() < Duration::from_secs(10));
    let said = held.said();
    assert!(!said.contains("drive failed"), "{said}");
    assert!(!said.contains("launched "), "{said}");
    assert_eq!(world.launch_files(), 0, "{said}");
    let log = world.pass_logs();
    assert!(!log.contains("failed:"), "{log}");
    // A map cut in the walk is logged as a pass, one cut while prepared not.
    let expected = if hung == Hung::Probe("capacity") {
        " pass "
    } else {
        "skipped: interrupted"
    };
    assert!(log.contains(expected), "{log}\n{said}");
    // A cut while p is prepared leaves q unprepared: no pass of q is logged.
    // A cut in the walk comes after both are prepared: their capacities are
    // asked together, so q's probe may have started; the exit above ended it.
    let probe = match hung {
        Hung::Probe(probe) => probe,
        Hung::OwnRead => {
            let q_logged = std::fs::read_dir(world.state.join("drive"))
                .expect("drive")
                .flatten()
                .any(|entry| {
                    entry.file_name().to_string_lossy().ends_with("-q")
                        && entry.path().join("pass.log").exists()
                });
            assert!(!q_logged, "{log}");
            ""
        }
    };
    if hung == Hung::Probe("capacity") {
        return;
    }
    let parents = world.parents();
    let second = parents
        .lines()
        .find(|line| line.contains(&format!("programme {probe}")) && line.contains("programmes/q"));
    assert_eq!(second, None, "{parents}");
}

#[test]
fn a_sigterm_during_the_pass_s_own_git_read_ends_the_tick_at_once() {
    a_signalled_tick_leaves(Hung::OwnRead, libc::SIGTERM, 143);
}

#[test]
fn a_sigint_during_the_pass_s_own_git_read_ends_the_tick_at_once() {
    a_signalled_tick_leaves(Hung::OwnRead, libc::SIGINT, 130);
}

#[test]
fn a_sigterm_during_capacity_ends_the_tick_at_once() {
    a_signalled_tick_leaves(Hung::Probe("capacity"), libc::SIGTERM, 143);
}

/// Which of a `follow-ups` pass's stranded reads hangs.
#[derive(Clone, Copy)]
enum StrandedRead {
    /// The branch tips `standing` reads.
    Standing,
    /// The listing of the driven maps.
    DrivenSlugs,
}

/// `programme drive follow-ups` signalled while its `hung` read hangs, with
/// a branch of another map that needs a session: without it `standing` runs
/// no git and the driven maps are never listed.
fn a_signalled_drive_reads_as_interrupted(hung: StrandedRead, signal: libc::c_int, code: i32) {
    use greenlift_programme::programme::stranded::ledger::{Judged, Ledger};
    use greenlift_programme::programme::stranded::Class;
    let name = match hung {
        StrandedRead::Standing => "standing",
        StrandedRead::DrivenSlugs => "driven",
    };
    let world = World::new(&format!("sig-{name}-{signal}"));
    world.set_maps(&[("follow-ups", APPROVED, &[]), ("p", APPROVED, &[])]);
    let branch = "prog/gone/t9";
    git(&world.repo(), &["branch", branch]);
    let head = git_command(&world.repo())
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("git runs");
    let mut ledger = Ledger::default();
    ledger.repository("alpha").replace_branches(
        vec![Judged {
            branch: branch.to_string(),
            class: Class::Unreviewed,
            head: text(&head.stdout).trim().to_string(),
            pr: None,
        }],
        1,
    );
    std::fs::create_dir_all(world.state.join("orchestrator")).expect("orchestrator");
    ledger
        .store(&world.state.join("orchestrator/stranded.json"))
        .expect("ledger");
    let tips = "*for-each-ref*objectname* refs/heads/ refs/remotes/origin/";
    let marked = world.out.join("marked").display().to_string();
    let always = world.repo().join(".git/HEAD").display().to_string();
    let own = match hung {
        StrandedRead::Standing => (tips, always.as_str()),
        StrandedRead::DrivenSlugs => {
            std::fs::write(world.out.join("mark"), tips).expect("mark");
            ("*", marked.as_str())
        }
    };
    let dir = world.repo().join("docs/programmes/follow-ups");
    let mut held = world.held_on(
        &["drive", "follow-ups", "--dir", dir.to_str().expect("utf8")],
        "",
        Some(own),
        &world.root.join("no-sweep.py"),
    );
    held.signal(signal);
    assert_eq!(held.exit_code(Duration::from_secs(10)), Some(code));
    let [stdout, stderr] = ["stdout", "stderr"]
        .map(|name| std::fs::read_to_string(world.out.join(name)).expect("output"));
    let interrupted: Vec<&str> = stderr
        .lines()
        .filter(|line| line.contains("interrupted"))
        .collect();
    // The pass says it once; the last line is the process's own, on any
    // signal.
    assert_eq!(
        interrupted,
        [
            "skipped: interrupted",
            "greenlift: interrupted; nothing more was started"
        ],
        "{stderr}"
    );
    assert!(!stderr.contains("stranded work not taken"), "{stderr}");
    assert!(stdout.contains("idle: interrupted"), "{stdout}");
    assert!(!stdout.contains("nothing to start"), "{stdout}");
    assert!(!stdout.contains("stranded:"), "{stdout}");
    let log = world.pass_logs();
    assert!(log.contains("skipped: interrupted"), "{log}");
}

#[test]
fn a_sigterm_during_the_branch_tips_reads_as_interrupted() {
    a_signalled_drive_reads_as_interrupted(StrandedRead::Standing, libc::SIGTERM, 143);
}

#[test]
fn a_sigint_during_the_branch_tips_reads_as_interrupted() {
    a_signalled_drive_reads_as_interrupted(StrandedRead::Standing, libc::SIGINT, 130);
}

#[test]
fn a_sigterm_during_the_driven_maps_listing_reads_as_interrupted() {
    a_signalled_drive_reads_as_interrupted(StrandedRead::DrivenSlugs, libc::SIGTERM, 143);
}

#[test]
fn a_sigint_during_the_driven_maps_listing_reads_as_interrupted() {
    a_signalled_drive_reads_as_interrupted(StrandedRead::DrivenSlugs, libc::SIGINT, 130);
}

#[test]
fn a_sigterm_during_a_claim_waits_for_it_then_releases_it() {
    let world = World::new("sig-claim");
    let dir = world.map_dir();
    let mut held = world.held(
        &["drive", "p", "--dir", dir.to_str().expect("utf8")],
        "*programme claim *",
        &world.root.join("no-sweep.py"),
    );
    held.signal(libc::SIGTERM);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(
        held.child.try_wait().expect("wait"),
        None,
        "{}",
        held.said()
    );
    std::fs::write(world.out.join("let-go"), "").expect("let the claim go");
    assert_eq!(held.exit_code(Duration::from_secs(30)), Some(143));
    let said = held.said();
    assert!(said.contains("claimed t1"), "{said}");
    assert!(!said.contains("could not release"), "{said}");
    assert_eq!(world.launch_files(), 0, "{said}");
    let parents = world.parents();
    assert!(parents.contains("programme release p t1 "), "{parents}");
    let claims: Vec<PathBuf> = std::fs::read_dir(world.state.join("claims"))
        .expect("claims")
        .flatten()
        .map(|repo| repo.path().join("p/t1.toml"))
        .filter(|claim| claim.exists())
        .collect();
    assert!(claims.is_empty(), "{claims:?}");
}

#[test]
fn a_sigterm_during_the_hourly_reaps_probe_ends_the_tick_without_a_sweep() {
    let world = World::new("sig-reap");
    world.set_maps(&[("p", APPROVED, &[]), ("q", APPROVED, &[])]);
    for slug in ["p", "q"] {
        let dir = world.repo().join("docs/programmes").join(slug);
        let text = ticket("closed", "", "Done") + "\n## Resolution\n\nDone.\n";
        std::fs::write(dir.join("t9.md"), text).expect("ticket");
    }
    git(&world.repo(), &["add", "-A"]);
    git(&world.repo(), &["commit", "-q", "-m", "closed"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    git(&world.repo(), &["fetch", "-q", "origin"]);
    let marker = world.root.join("swept");
    let sweep = world.root.join("sweep.py");
    std::fs::write(&sweep, format!("open('{}', 'w')\n", marker.display())).expect("sweep");
    let root = world.root.to_str().expect("utf8").to_string();
    // The reap's probe alone ends at `--no-fetch`: a pass names its driver.
    let mut held = world.held(
        &["tick", "--root", &root],
        "*programme launches *--json --no-fetch",
        &sweep,
    );
    held.signal(libc::SIGTERM);
    assert_eq!(held.exit_code(Duration::from_secs(10)), Some(143));
    let said = held.said();
    assert!(!said.contains("greenlift: reap p"), "{said}");
    let log = std::fs::read_to_string(world.state.join("orchestrator/reap.log")).expect("reap.log");
    assert!(log.contains("reap --all (interrupted, exit 143)"), "{log}");
    assert!(!said.contains("sweep"), "{said}");
    assert!(!marker.exists(), "{said}");
    let parents = world.parents();
    let second = parents
        .lines()
        .find(|line| line.contains("programme launches q ") && line.ends_with("--no-fetch"));
    assert_eq!(second, None, "{parents}");
}

/// A `git` on the world's `PATH` that hangs on map p's `for-each-ref` during
/// p's own pass: not in a probe (`GREENLIFT_DRIVE_PASS` set), and not in the
/// reads that order the round, which run before p's drive lock file exists.
fn hang_the_branch_heads_of_p(world: &World) {
    let path = std::env::var_os("PATH").expect("PATH");
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .expect("git on PATH");
    let fake = world.bin_dir.join("git");
    let script = format!(
        "case \"$*\" in\n\
         *for-each-ref*refs/heads/prog/p/*)\n\
         \x20 if [ -z \"$GREENLIFT_DRIVE_PASS\" ]; then\n\
         \x20   for lock in '{}'/drive/*-p.lock; do\n\
         \x20     [ -e \"$lock\" ] && exec sleep 60\n\
         \x20   done\n\
         \x20 fi ;;\n\
         esac\n\
         exec '{}' \"$@\"\n",
        world.state.display(),
        real.display()
    );
    shell_script(&fake, &script);
}

#[test]
fn a_map_whose_git_reads_pass_their_wall_fails_and_the_next_map_runs() {
    let world = World::new("reads-wall");
    let q = world.repo().join("docs/programmes/q");
    std::fs::create_dir_all(&q).expect("programme dir");
    std::fs::write(q.join("map.md"), MAP).expect("map");
    std::fs::write(q.join("t1.md"), ticket("open", "", "One of q")).expect("ticket");
    git(&world.repo(), &["add", "."]);
    git(&world.repo(), &["commit", "-q", "-m", "q"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    hang_the_branch_heads_of_p(&world);

    let out = world
        .command(&["drive", "--all", "--root"])
        .arg(&world.root)
        .env("GREENLIFT_DRIVE_READS_WALL_SECS", "10")
        .output()
        .expect("greenlift runs");
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(1), "{stdout}\n{stderr}");
    assert!(
        stderr.contains(
            "alpha/p: drive failed: programme drive: programme git reads: \
             timed out after 10 s (cut at the branch heads)"
        ),
        "{stderr}"
    );
    let failures = stderr
        .lines()
        .filter(|line| line.contains("timed out after"))
        .count();
    assert_eq!(failures, 1, "one failure line: {stderr}");
    assert!(!stderr.contains("git cut"), "{stderr}");
    assert!(!stderr.contains("skipped this pass"), "{stderr}");
    assert!(stdout.contains("alpha/q: launched t1"), "{stdout}");
}

/// A `git` on the world's `PATH` that hangs when `"$PWD $*"` matches `pattern`
/// before any drive lock file exists: a read that orders the round.
fn hang_an_ordering_read(world: &World, pattern: &str) {
    let path = std::env::var_os("PATH").expect("PATH");
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .expect("git on PATH");
    let fake = world.bin_dir.join("git");
    let script = format!(
        "case \"$PWD $*\" in\n\
         {pattern})\n\
         \x20 started=\n\
         \x20 for lock in '{}'/drive/*.lock; do [ -e \"$lock\" ] && started=1; done\n\
         \x20 [ -z \"$started\" ] && exec sleep 60 ;;\n\
         esac\n\
         exec '{}' \"$@\"\n",
        world.state.display(),
        real.display()
    );
    shell_script(&fake, &script);
}

#[test]
fn a_cut_ordering_read_names_its_map_and_the_map_read_before_it_runs() {
    let world = World::new("order-wall");
    world.set_maps(&[
        ("p", APPROVED, &[("t1", "")]),
        ("q", APPROVED, &[("t5", "")]),
    ]);
    hang_an_ordering_read(&world, "*for-each-ref*refs/heads/prog/q/*");

    let out = world
        .command(&["drive", "--all", "--no-fetch", "--root"])
        .arg(&world.root)
        .env("GREENLIFT_DRIVE_READS_WALL_SECS", "30")
        .output()
        .expect("greenlift runs");
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(1), "{stdout}\n{stderr}");
    let cuts: Vec<&str> = stderr
        .lines()
        .filter(|line| line.contains("timed out after"))
        .collect();
    assert_eq!(cuts.len(), 1, "one cut line: {stderr}");
    assert!(
        cuts[0].starts_with(
            "greenlift: cannot drive alpha/q: timed out after 10 s of git reads ordering \
             the round; not read: the rest of alpha;"
        ),
        "{stderr}"
    );
    assert!(cuts[0].contains(" drive --all --root "), "{stderr}");
    assert!(stderr.contains("drive failed for: alpha/q\n"), "{stderr}");
    assert!(!stderr.contains("standings unread"), "{stderr}");
    assert!(stdout.contains("alpha/p: launched t1"), "{stdout}");
    assert!(!stdout.contains("alpha/q"), "{stdout}");
}

#[test]
fn a_repository_whose_listing_is_cut_leaves_the_next_one_driven() {
    let world = World::new("order-list");
    let beta = sibling_with_ticket(&world, "beta", "open");
    std::fs::write(beta.join("docs/programmes/q/map.md"), MAP).expect("map");
    git(&beta, &["add", "."]);
    git(&beta, &["commit", "-q", "-m", "map"]);
    git(&beta, &["push", "-q", "origin", "main"]);
    hang_an_ordering_read(&world, "*\"/alpha \"*|*/alpha/*");

    let out = world
        .command(&["drive", "--all", "--no-fetch", "--root"])
        .arg(&world.root)
        // Not alpha, whose every git the fake would take for a read of it.
        .current_dir(&world.root)
        .env("GREENLIFT_DRIVE_READS_WALL_SECS", "30")
        .output()
        .expect("greenlift runs");
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(1), "{stdout}\n{stderr}");
    assert!(
        stderr.contains(
            "greenlift: cannot drive alpha: timed out after 10 s of git reads ordering \
             the round; not read: the rest of alpha;"
        ),
        "{stderr}"
    );
    assert!(stdout.contains("beta/q: launched b1"), "{stdout}");
}

#[test]
fn a_round_whose_wall_is_spent_counts_the_repositories_it_never_read() {
    let world = World::new("order-spent");
    let first = sibling_with_ticket(&world, "b01", "open");
    std::fs::write(first.join("docs/programmes/q/map.md"), MAP).expect("map");
    git(&first, &["add", "."]);
    git(&first, &["commit", "-q", "-m", "map"]);
    git(&first, &["push", "-q", "origin", "main"]);
    let names = (2..=23)
        .map(|n| format!("b{n:02}"))
        .chain(["omega".to_string()]);
    for name in names {
        git(&world.root, &["clone", "-q", "b01.git", &name]);
    }
    // alpha and the 23 others are three for each of the 8 threads, and each
    // takes its third of the wall; omega is left.
    hang_an_ordering_read(&world, "*\"/alpha status\"*|*/b[0-9][0-9]\" status\"*");

    let out = world
        .command(&["drive", "--all", "--no-fetch", "--root"])
        .arg(&world.root)
        .current_dir(&world.root)
        .env("GREENLIFT_DRIVE_READS_WALL_SECS", "9")
        .output()
        .expect("greenlift runs");
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(1), "{stdout}\n{stderr}");
    let (_, unread) = stderr
        .split_once(
            "greenlift: cannot drive the round: timed out after 9 s of git reads ordering \
             the round; not read: ",
        )
        .unwrap_or_else(|| panic!("no line for the round: {stderr}"));
    let count = unread
        .split(' ')
        .next()
        .and_then(|count| count.parse::<usize>().ok());
    // A loaded host may leave more than omega.
    assert!(count.is_some_and(|count| count >= 1), "{stderr}");
    assert!(!stdout.contains("omega/q:"), "{stdout}");
}

#[test]
fn a_named_drive_whose_fetch_the_wall_cuts_fails_once() {
    let world = World::new("reads-wall-fetch");
    // Origin answers after a minute; the wall, 3 s, is under the fetch's
    // own backstop, so the budget is what cuts it.
    git(
        &world.repo(),
        &[
            "config",
            "remote.origin.uploadpack",
            "sleep 60; git-upload-pack",
        ],
    );
    let dir = world.map_dir();
    let out = world
        .command(&["drive", "p", "--dir", dir.to_str().expect("utf8")])
        .env("GREENLIFT_DRIVE_READS_WALL_SECS", "3")
        .output()
        .expect("greenlift runs");
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(1), "{stdout}\n{stderr}");
    let failures = stderr
        .lines()
        .filter(|line| line.contains("timed out after 3 s (cut at the map)"))
        .count();
    assert_eq!(failures, 1, "one failure line: {stderr}");
    assert!(!stderr.contains("fetch failed"), "{stderr}");
    assert!(!stderr.contains("run with --no-fetch"), "{stderr}");
    // The cut came before the map was read, and `pass.log` still records it.
    let pass_log = std::fs::read_dir(world.state.join("drive"))
        .expect("drive")
        .flatten()
        .map(|entry| entry.path().join("pass.log"))
        .find(|path| path.exists())
        .expect("pass.log");
    let log = std::fs::read_to_string(pass_log).expect("read");
    assert!(
        log.lines()
            .any(|line| line.contains("failed: ") && line.contains("(cut at the map)")),
        "{log}"
    );
}

/// A pass says what it does with a held ticket itself; the frontier's own
/// stderr line is `programme frontier`'s alone. Its ready rows are the ones
/// the pass would start.
#[test]
fn a_pass_drops_the_frontiers_diagnostics_and_starts_the_rows_it_prints() {
    let world = World::new("held-quiet");
    let dir = world.map_dir();
    let held = format!(
        "{}\n## Handoff\n\nheld: a secret\n",
        ticket("open", "", "Two")
    );
    std::fs::write(dir.join("t2.md"), held).expect("ticket");
    git(&world.repo(), &["commit", "-q", "-am", "hold t2"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let dir = dir.to_str().expect("utf8");
    let frontier = world.run(&["frontier", dir, "--no-fetch", "--json"]);
    let said = String::from_utf8_lossy(&frontier.stderr).into_owned();
    assert!(said.contains("t2"), "frontier names the hold: {said}");
    let rows: Value = serde_json::from_slice(&frontier.stdout).expect("rows");
    let ids: Vec<&str> = rows
        .as_array()
        .expect("an array")
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    assert_eq!(ids, ["t1", "t3"]);

    let out = world.drive(&["--dry-run", "--no-fetch"]);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{stderr}");
    assert!(!stderr.contains(said.trim()), "{stderr}");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    for id in ids {
        assert!(stdout.contains(id), "{id}: {stdout}");
    }
}

/// The pass resolves its map twice, before and under its lock.
#[test]
fn a_note_on_local_work_set_aside_is_said_once_a_pass() {
    let world = World::new("set-aside");
    let repo = world.repo();
    std::fs::write(
        world.map_dir().join("t5.md"),
        ticket("open", "", "Five, on origin only"),
    )
    .expect("ticket");
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "t5"]);
    git(&repo, &["push", "-q", "origin", "main"]);
    git(&repo, &["reset", "-q", "--hard", "HEAD~1"]);
    let edited = world.map_dir().join("t1.md");
    std::fs::write(&edited, ticket("open", "", "One, edited")).expect("edit");
    let long_ago = std::time::UNIX_EPOCH + Duration::from_secs(946_684_800);
    std::fs::File::options()
        .write(true)
        .open(&edited)
        .and_then(|file| file.set_modified(long_ago))
        .expect("mtime");
    let out = world.drive(&["--dry-run", "--no-fetch"]);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(
        stderr.matches("local work older than").count(),
        1,
        "{stderr}"
    );
}

/// The cluster launcher: it notes each start, then ends as `FAKE_LAUNCH` in
/// its file says: `75` for an actor that never started, else a fork PR hold.
const LAUNCHER: &str = r#"sid=""
prev=""
for a in "$@"; do
  if [ "$prev" = "--session-id" ]; then sid="$a"; fi
  prev="$a"
done
echo "$sid" >> "$FAKE_DIR/cluster-starts"
if [ -e "$FAKE_DIR/setup-fails" ]; then
  echo "setup failed: no atespace" >&2
  exit 75
fi
printf '{"type":"result","is_error":false,"session_id":"%s","result":"pushed\\nHELD fork-pr: https://github.com/acme/alpha/pull/7"}\n' "$sid"
"#;

const GH: &str = r#"if [ "$1 $2" = "pr view" ]; then cat "$FAKE_DIR/pr.json"; exit 0; fi
exit 1
"#;

const GREENGATE: &str = r#"if [ "$1" = "ship" ]; then
  echo "$*" >> "$FAKE_DIR/ships"
  printf 'greengate: ship: why: a check cannot be judged\ngreengate: ship: next: read it\n' >&2
  exit "$(cat "$FAKE_DIR/ship-exit" 2>/dev/null || echo 0)"
fi
exit 1
"#;

impl World {
    fn script(&self, name: &str, body: &str) -> PathBuf {
        let path = self.bin_dir.join(name);
        shell_script(&path, body);
        path
    }

    /// A world of one ticket, `t1`, eligible for one cluster seat, whose
    /// origin reads as a GitHub repository served from the local bare one.
    fn clustered(tag: &str) -> Self {
        let world = Self::new(tag);
        for id in ["t2", "t3", "t4"] {
            std::fs::remove_file(world.map_dir().join(format!("{id}.md"))).expect("remove");
        }
        world.commit("one ticket");
        git(
            &world.repo(),
            &[
                "remote",
                "set-url",
                "origin",
                "git@github.com:acme/alpha.git",
            ],
        );
        let launcher = world.script("launch.sh", LAUNCHER);
        world.script("gh", GH);
        world.script("greengate", GREENGATE);
        world.script("kubectl-ate", "echo 'NAME STATE'\n");
        // Each model run's brief, then the usual fake.
        std::fs::rename(
            world.bin_dir.join("claude"),
            world.bin_dir.join("claude-fake"),
        )
        .expect("rename");
        world.script(
            "claude",
            "printf '%s\\n' \"$2\" >> \"$FAKE_DIR/briefs\"\n\
             exec \"$(dirname \"$0\")/claude-fake\" \"$@\"\n",
        );
        std::fs::write(
            world.root.join("config/machine.toml"),
            format!(
                "schema_version = 1\n\n[resources]\ncluster_seats = 1\n\n[drive]\nmain_red_guard = false\n\n\
                 [drive.cluster.alpha]\nlauncher = \"{}\"\nfork = \"bot/alpha\"\n",
                launcher.display()
            ),
        )
        .expect("machine.toml");
        world.pr("bot", "prog/p/t1");
        world
    }

    fn commit(&self, message: &str) {
        let repo = self.repo();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", message]);
        let origin = self.root.join("origin.git");
        let origin = origin.to_str().expect("utf8");
        git(&repo, &["push", "-q", origin, "main"]);
        git(
            &repo,
            &["fetch", "-q", origin, "+main:refs/remotes/origin/main"],
        );
    }

    /// What the forge says of pull request 7.
    fn pr(&self, owner: &str, branch: &str) {
        let pr = serde_json::json!({
            "number": 7, "state": "OPEN", "headRefName": branch, "headRefOid": "0",
            "isDraft": false, "mergeable": "MERGEABLE", "body": "",
            "url": "https://github.com/acme/alpha/pull/7", "isCrossRepository": true,
            "headRepository": {"name": "alpha"}, "headRepositoryOwner": {"login": owner},
        });
        std::fs::write(self.out.join("pr.json"), pr.to_string()).expect("pr");
    }

    fn said(&self, file: &str) -> String {
        std::fs::read_to_string(self.out.join(file)).unwrap_or_default()
    }

    fn pass(&self) -> String {
        let output = self.drive(&[]);
        assert!(output.status.success(), "{}", text(&output.stderr));
        text(&output.stdout)
    }

    /// Starts `t1` in the cluster and waits for the actor's end.
    fn start_in_cluster(&self) {
        let output = self.drive(&[]);
        let said = text(&output.stdout);
        assert!(
            said.contains(" in the cluster"),
            "{said}{}",
            text(&output.stderr)
        );
        self.wait_for_results(1);
    }

    fn event_kinds(&self) -> Vec<String> {
        self.runs()
            .lines()
            .filter_map(|line| line.split('\t').nth(1))
            .filter(|kind| *kind != "drained")
            .map(str::to_string)
            .collect()
    }

    fn store_path(&self) -> PathBuf {
        std::fs::read_dir(self.state.join("drive"))
            .expect("drive dir")
            .flatten()
            .map(|entry| entry.path().join("events.json"))
            .find(|path| path.exists())
            .expect("events.json")
    }
}

#[test]
fn an_actor_that_never_started_keeps_its_claim_until_the_mac_starts_the_ticket() {
    let world = World::clustered("unstarted");
    std::fs::write(world.out.join("setup-fails"), "").expect("flag");
    world.start_in_cluster();
    // A disk under its floor: the launches are read and nothing starts.
    let mut command = world.command(&["drive", "p", "--dir"]);
    command.arg(world.map_dir());
    let output = command
        .env("GREENLIFT_DISK_FLOOR_GIB", "1000000")
        .output()
        .expect("drive");
    let said = text(&output.stdout);
    assert!(
        said.contains("cluster start failed t1: no actor started"),
        "{said}"
    );
    assert!(said.contains(".err); Mac until tomorrow UTC"), "{said}");
    let dir = world.map_dir();
    let launches = world.run(&[
        "launches",
        "p",
        "--dir",
        dir.to_str().expect("utf8"),
        "--json",
    ]);
    let rows: Value = serde_json::from_slice(&launches.stdout).expect("json");
    assert_eq!(rows[0]["claim_held"], true, "{rows}");
    assert!(world.event_kinds().is_empty(), "{}", world.runs());

    // The Mac's start, with a launcher in the drive's own environment.
    let sentinel = world.script(
        "sentinel",
        "case \"$2\" in *'Do ticket '*) touch \"$FAKE_DIR/sentinel\";; esac\nexit 1\n",
    );
    let mut command = world.command(&["drive", "p", "--dir"]);
    command.arg(world.map_dir());
    let output = command
        .env("GREENLIFT_LAUNCHER", &sentinel)
        .output()
        .expect("drive");
    let said = text(&output.stdout);
    assert!(said.contains("launched t1 "), "{said}");
    assert!(!said.contains("in the cluster"), "{said}");
    assert!(!said.contains("cluster start failed"), "said once: {said}");
    world.wait_for_results(2);
    assert!(
        !world.out.join("sentinel").exists(),
        "GREENLIFT_LAUNCHER leaked"
    );
    assert_eq!(world.said("cluster-starts").lines().count(), 1);
    let events = std::fs::read_to_string(world.state.join("orchestrator/events.jsonl"))
        .expect("events.jsonl");
    assert_eq!(
        events.matches("cluster_start_failed").count(),
        1,
        "{events}"
    );
}

#[test]
fn a_fork_pr_is_shipped_once_and_folded_as_done() {
    let world = World::clustered("ship");
    world.start_in_cluster();
    let said = world.pass();
    assert!(
        said.contains("shipped t1 https://github.com/acme/alpha/pull/7"),
        "{said}"
    );
    world.wait_for_runs(1);
    world.wait_for_run_exits(1);
    world.pass();
    assert_eq!(world.event_kinds(), ["done"]);
    assert_eq!(world.said("ships"), "ship 7 --wait 0 --json\n");
    let briefs = world.said("briefs");
    assert!(
        briefs.contains("DONE https://github.com/acme/alpha/pull/7"),
        "{briefs}"
    );
}

#[test]
fn a_pull_request_of_another_fork_or_branch_is_held_and_not_shipped() {
    for (tag, owner, branch) in [
        ("other-fork", "eve", "prog/p/t1"),
        ("other-branch", "bot", "main"),
    ] {
        let world = World::clustered(tag);
        world.pr(owner, branch);
        world.start_in_cluster();
        let said = world.pass();
        assert!(said.contains("not shipped t1: its head "), "{said}");
        world.wait_for_runs(1);
        world.wait_for_run_exits(1);
        world.pass();
        assert_eq!(world.event_kinds(), ["held"], "{tag}");
        assert_eq!(world.said("ships"), "", "{tag}");
        let briefs = world.said("briefs");
        assert!(briefs.contains("ran in a cluster actor"), "{briefs}");
        assert!(!briefs.contains("greengate ship 7"), "{briefs}");
    }
}

#[test]
fn a_pending_ship_is_waited_on_for_two_hours_then_held() {
    let world = World::clustered("pending");
    std::fs::write(world.out.join("ship-exit"), "11").expect("exit");
    world.start_in_cluster();
    for _ in 0..2 {
        let said = world.pass();
        assert!(
            said.contains("waiting t1: https://github.com/acme/alpha/pull/7 (greengate ship exit 11: a check cannot be judged), asked since "),
            "{said}"
        );
    }
    assert!(world.runs().is_empty(), "{}", world.runs());
    let path = world.store_path();
    let mut store = store_of(path.parent().expect("programme dir"));
    let ships = store["cluster"]["ships"].as_object_mut().expect("ships");
    for memo in ships.values_mut() {
        let first = memo["first_asked"].as_i64().expect("first");
        memo["first_asked"] = (first - 2 * 3600).into();
    }
    std::fs::write(&path, store.to_string()).expect("store");
    world.pass();
    world.wait_for_runs(1);
    world.wait_for_run_exits(1);
    world.pass();
    assert_eq!(world.event_kinds(), ["held"]);
    let briefs = world.said("briefs");
    assert!(
        briefs.contains("); not shipped after 2 h: ") && briefs.contains(" && greengate ship 7."),
        "{briefs}"
    );
}

#[test]
fn a_remembered_merge_is_folded_though_its_ticket_closed() {
    let world = World::clustered("remembered");
    std::fs::write(world.out.join("ship-exit"), "11").expect("exit");
    world.start_in_cluster();
    world.pass();
    // The merge was remembered and the pass died before the event.
    let path = world.store_path();
    let mut store = store_of(path.parent().expect("programme dir"));
    let ships = store["cluster"]["ships"].as_object_mut().expect("ships");
    for memo in ships.values_mut() {
        memo["outcome"] = serde_json::json!({"merged": "https://github.com/acme/alpha/pull/7"});
    }
    std::fs::write(&path, store.to_string()).expect("store");
    std::fs::write(
        world.map_dir().join("t1.md"),
        format!("{}\n## Resolution\n\nDone.\n", ticket("closed", "", "One")),
    )
    .expect("ticket");
    world.commit("close t1");
    world.pass();
    world.wait_for_runs(1);
    assert_eq!(world.event_kinds(), ["done"]);
    assert_eq!(world.said("ships").lines().count(), 1);
}

/// A second repository beside the world's, with an origin and one ticket.
fn sibling_with_ticket(world: &World, name: &str, status: &str) -> PathBuf {
    let repo = world.root.join(name);
    let dir = repo.join("docs/programmes/q");
    std::fs::create_dir_all(&dir).expect("programme dir");
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("b1.md"), ticket(status, "", "Cause")).expect("ticket");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let origin = world.root.join(format!("{name}.git"));
    let origin = origin.to_str().expect("utf8");
    git(
        &world.root,
        &[
            "clone",
            "-q",
            "--bare",
            repo.to_str().expect("utf8"),
            origin,
        ],
    );
    git(&repo, &["remote", "add", "origin", origin]);
    git(&repo, &["fetch", "-q", "origin"]);
    git(&repo, &["remote", "set-head", "origin", "main"]);
    repo
}

/// Through real drive passes: a `held_on` ticket waits while its cause in
/// another repository is open and starts once it reads closed there, with no
/// edit to it; a hold that waits on the person is paged once, not per pass.
#[test]
fn a_held_on_ticket_starts_once_its_cause_closes_and_a_due_hold_pages_once() {
    let world = World::new("held-on");
    sibling_with_ticket(&world, "beta", "open");
    let held_on = ticket("open", "", "One").replace(
        "blocked_by = []\n",
        "blocked_by = []\nheld_on = [\"beta:q/b1\"]\n",
    );
    std::fs::write(world.map_dir().join("t1.md"), held_on).expect("t1");
    let person = format!(
        "{}\n## Handoff\n\nheld: person: pick a vendor\n",
        ticket("open", "", "Two")
    );
    std::fs::write(world.map_dir().join("t2.md"), person).expect("t2");
    git(&world.repo(), &["commit", "-q", "-am", "hold t1 and t2"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let reviews = || {
        std::fs::read_to_string(world.state.join("orchestrator/events.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains("\"hold_review\""))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };

    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(
        !stdout.contains("launched t1"),
        "t1 waits on beta: {stdout}"
    );
    assert!(
        !stdout.contains("launched t2"),
        "t2 waits on the person: {stdout}"
    );
    let paged = reviews();
    assert_eq!(paged.len(), 1, "{paged:?}");
    assert!(paged[0].contains("\"ticket\":\"t2\""), "{paged:?}");
    assert!(paged[0].contains("\"review_by\":\"person\""), "{paged:?}");

    let out = world.drive(&[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(reviews().len(), 1, "a second pass pages nothing new");

    // The cause closes on beta's origin, pushed from another clone: beta's
    // own `origin/main` learns it only through the drive's fetch, and t1 is
    // not edited.
    let other = world.root.join("beta-other");
    let origin = world.root.join("beta.git");
    let (origin, other_path) = (
        origin.to_str().expect("utf8"),
        other.to_str().expect("utf8"),
    );
    git(&world.root, &["clone", "-q", origin, other_path]);
    std::fs::write(
        other.join("docs/programmes/q/b1.md"),
        ticket("closed", "", "Cause"),
    )
    .expect("close");
    git(&other, &["commit", "-q", "-am", "close b1"]);
    git(&other, &["push", "-q", "origin", "main"]);
    let out = world.drive(&[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(
        stdout.contains("launched t1"),
        "{stdout}\n{}",
        text(&out.stderr)
    );
    assert_eq!(reviews().len(), 1);
}

/// A `git` on the world's `PATH` that logs each `remote get-url` it is asked
/// in `$FAKE_DIR/get-url.log`, as the checkout, a tab and the command line of
/// the process that asked, and hangs it in a checkout named `h<n>`. Every
/// call's asking command line goes to `$FAKE_DIR/callers.log`, and to
/// `$FAKE_DIR/told.log` with what the drive pass told that process: a tab, the
/// pass's mark, a tab, the checkouts that timed out, a tab, and those left
/// unread, each list as the process got it.
fn hang_the_origins_of_h(world: &World) {
    let path = std::env::var_os("PATH").expect("PATH");
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .expect("git on PATH");
    let fake = world.bin_dir.join("git");
    let script = format!(
        "caller=$(ps -ww -o args= -p \"$PPID\")\n\
         echo \"$caller\" >> \"$FAKE_DIR/callers.log\"\n\
         printf '%s\\t%s\\t%s\\t%s\\n' \"$caller\" \"$GREENLIFT_DRIVE_PASS\" \
         \"$GREENLIFT_ORIGIN_TIMED_OUT\" \"$GREENLIFT_ORIGIN_NOT_READ\" \
         >> \"$FAKE_DIR/told.log\"\n\
         case \"$*\" in\n\
         *'remote get-url origin'*)\n\
         \x20 printf '%s\\t%s\\n' \"$PWD\" \"$caller\" >> \"$FAKE_DIR/get-url.log\"\n\
         \x20 case \"$PWD\" in */h[0-9]) exec sleep 60 ;; esac ;;\n\
         esac\n\
         exec '{}' \"$@\"\n",
        real.display()
    );
    shell_script(&fake, &script);
}

/// Three hung checkouts, and `t1` and `t2` held on causes in repositories
/// that only their origins name; `t3` is ready.
fn world_with_hung_origins(tag: &str) -> World {
    let world = World::new(tag);
    for name in ["beta", "gamma"] {
        let repo = sibling_with_ticket(&world, name, "open");
        // Renamed: `beta` now names it only through its origin.
        std::fs::rename(&repo, world.root.join(format!("{name}-local"))).expect("rename");
    }
    for name in ["h1", "h2", "h3"] {
        let checkout = world.root.join(name);
        std::fs::create_dir_all(&checkout).expect("dir");
        git(&checkout, &["init", "-q"]);
    }
    for (id, cause) in [("t1", "beta:q/b1"), ("t2", "gamma:q/b1")] {
        let held = ticket("open", "", id).replace(
            "blocked_by = []\n",
            &format!("blocked_by = []\nheld_on = [\"{cause}\"]\n"),
        );
        std::fs::write(world.map_dir().join(format!("{id}.md")), held).expect("held");
    }
    git(&world.repo(), &["commit", "-q", "-am", "hold t1 and t2"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    hang_the_origins_of_h(&world);

    world
}

/// Three hung checkouts and two `held_on` causes known only by their
/// repositories' origins: the round's resolutions share one 30 s wall and
/// ask each checkout once, where each would otherwise wait 30 s again.
/// No duration is asserted: the call log and the one line do not depend on
/// the round's total time, and the unit test
/// `a_checkout_unseen_once_the_wall_is_spent_is_not_started` holds the sum.
#[test]
fn hung_checkouts_cost_one_origin_wall_in_a_round_and_are_named() {
    let world = world_with_hung_origins("origins-wall");

    let out = world
        .command(&["drive", "--all", "--no-fetch", "--dry-run", "--root"])
        .arg(&world.root)
        .current_dir(&world.root)
        .output()
        .expect("greenlift runs");
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    // The gate knows a checkout by its canonical path.
    let root = std::fs::canonicalize(&world.root).expect("root");
    let root = root.display();
    let lines: Vec<&str> = stderr
        .lines()
        .filter(|line| line.contains("origin reads stopped"))
        .collect();
    assert_eq!(
        lines,
        [format!(
            "greenlift: origin reads stopped at their 30 s wall in sum; timed out: {root}/h1, \
             {root}/h2, {root}/h3; others may be unread too, and renamed checkouts there are not \
             matched. To see why (Ctrl-C if it hangs), run: \
             git --git-dir={root}/h1/.git remote get-url origin"
        )],
        "{stderr}"
    );
    assert!(!stdout.contains("origin reads stopped"), "{stdout}");
    assert!(stdout.contains("would launch t3"), "{stdout}\n{stderr}");
    assert!(!stdout.contains("would launch t1"), "{stdout}");
    let log = std::fs::read_to_string(world.out.join("get-url.log")).expect("get-url log");
    for hung in ["h1", "h2", "h3"] {
        let asked = log
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .filter(|(checkout, _)| checkout.ends_with(&format!("/{hung}")))
            .count();
        assert_eq!(asked, 1, "{hung}: {log}");
    }
}

/// Which drive's `remote get-url origin` hangs.
#[derive(Clone, Copy)]
enum OriginRead {
    /// The listing of the checkouts a real drive makes first
    /// (`Cloner::sync`), with a checkout `h2` read beside the hung `h1`.
    Listing,
    /// The same listing with `h1` the last checkout read.
    ListingLast,
    /// The resolution of a `held_on` cause known only by its repository's
    /// origin (`load::origins`), which a dry run reaches first: it skips
    /// the listing.
    Resolution,
}

/// A Ctrl-C (or a supervisor's SIGTERM) while the drive waits on a hung
/// `remote get-url origin`: the drive exits within seconds with `code` and
/// leaves no `git` behind, though git runs in its own process group and a
/// terminal's SIGINT never reaches it.
fn a_signal_during_a_hung_origin_read_leaves(read: OriginRead, signal: libc::c_int, code: i32) {
    use std::os::unix::process::CommandExt;
    let world = World::new(match read {
        OriginRead::Listing => "sig-origin-list",
        OriginRead::ListingLast => "sig-origin-last",
        OriginRead::Resolution => "sig-origin-held",
    });
    let repo = sibling_with_ticket(&world, "beta", "open");
    std::fs::rename(&repo, world.root.join("beta-local")).expect("rename");
    // `h2` sorts after the hung `h1`, and is read beside it.
    let checkouts: &[&str] = match read {
        OriginRead::ListingLast => &["h1"],
        OriginRead::Listing | OriginRead::Resolution => &["h1", "h2"],
    };
    for name in checkouts {
        let checkout = world.root.join(name);
        std::fs::create_dir_all(&checkout).expect("dir");
        git(&checkout, &["init", "-q"]);
    }
    let held = ticket("open", "", "t1").replace(
        "blocked_by = []\n",
        "blocked_by = []\nheld_on = [\"beta:q/b1\"]\n",
    );
    std::fs::write(world.map_dir().join("t1.md"), held).expect("held");
    git(&world.repo(), &["commit", "-q", "-am", "hold t1"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let real = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .expect("git on PATH");
    // The hung git writes its pid, then becomes the `sleep`, so the pid in
    // `hung` is the process a cancel must end.
    let script = format!(
        "case \"$*\" in\n\
         *'remote get-url origin'*)\n\
         \x20 echo \"$PWD\" >> \"$FAKE_DIR/get-url.log\"\n\
         \x20 case \"$PWD\" in */h1) echo $$ >> \"$FAKE_DIR/hung\"; exec sleep 60 ;; esac ;;\n\
         esac\n\
         exec '{}' \"$@\"\n",
        real.display()
    );
    let fake = world.bin_dir.join("git");
    shell_script(&fake, &script);

    let file = |name: &str| std::fs::File::create(world.out.join(name)).expect("output");
    let args: &[&str] = match read {
        OriginRead::Listing | OriginRead::ListingLast => {
            &["drive", "--all", "--no-fetch", "--root"]
        }
        OriginRead::Resolution => &["drive", "--all", "--no-fetch", "--dry-run", "--root"],
    };
    let mut command = world.command(args);
    command
        .arg(&world.root)
        .current_dir(&world.root)
        .stdin(Stdio::null())
        .stdout(file("stdout"))
        .stderr(file("stderr"));
    // SAFETY: `signal` is async-signal-safe, and nothing else runs between
    // the fork and the exec.
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            Ok(())
        });
    }
    let list = world.state.join("orchestrator/repos.json");
    let list_before = std::fs::read_to_string(&list).ok();
    let mut drive = Held {
        child: command.spawn().expect("greenlift runs"),
        out: world.out.clone(),
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    let hung = || -> Vec<i32> {
        std::fs::read_to_string(world.out.join("hung"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.parse().ok())
            .collect()
    };
    while hung().is_empty() {
        let ended = drive.child.try_wait().expect("wait");
        assert!(
            ended.is_none() && Instant::now() < deadline,
            "no origin read hung ({ended:?}): {}",
            drive.said()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // The read has hung for a moment: the signal lands mid-read.
    std::thread::sleep(Duration::from_millis(500));
    let pids = hung();
    assert!(pids.iter().all(|&pid| alive(pid)), "{pids:?}");

    let signalled = Instant::now();
    drive.signal(signal);
    // Deferred, dry run included: dying of it would leave the git running.
    assert_eq!(drive.exit_code(Duration::from_secs(10)), Some(code));
    let took = signalled.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}: {}", drive.said());
    let said = drive.said();
    eprintln!("drive exited {took:?} after signal {signal}");
    assert!(
        said.contains("greenlift: interrupted; nothing more was started"),
        "{said}"
    );
    assert!(!said.contains("repositories not listed"), "{said}");
    assert!(!said.contains("launched "), "{said}");
    assert!(!said.contains("would launch"), "{said}");
    assert_eq!(world.launch_files(), 0, "{said}");
    // Reaped by now, or within a moment by init once its parent is gone.
    let gone_by = Instant::now() + Duration::from_secs(2);
    while pids.iter().any(|&pid| alive(pid)) && Instant::now() < gone_by {
        std::thread::sleep(Duration::from_millis(20));
    }
    let left: Vec<i32> = pids.into_iter().filter(|&pid| alive(pid)).collect();
    assert!(left.is_empty(), "git left running: {left:?}\n{said}");
    if matches!(read, OriginRead::Listing | OriginRead::ListingLast) {
        // Cut at `h1`: the list is not written, though `alpha`,
        // `beta-local` and `h2` were read beside it.
        assert_eq!(std::fs::read_to_string(&list).ok(), list_before, "{said}");
    }
}

#[test]
fn a_sigint_during_the_checkouts_origin_listing_ends_the_drive_and_its_git() {
    a_signal_during_a_hung_origin_read_leaves(OriginRead::Listing, libc::SIGINT, 130);
}

#[test]
fn a_sigint_during_the_last_checkout_s_origin_read_writes_no_list() {
    a_signal_during_a_hung_origin_read_leaves(OriginRead::ListingLast, libc::SIGINT, 130);
}

#[test]
fn a_sigint_during_a_held_on_origin_resolution_ends_the_drive_and_its_git() {
    a_signal_during_a_hung_origin_read_leaves(OriginRead::Resolution, libc::SIGINT, 130);
}

#[test]
fn a_sigterm_during_a_dry_run_s_origin_resolution_ends_the_drive_and_its_git() {
    a_signal_during_a_hung_origin_read_leaves(OriginRead::Resolution, libc::SIGTERM, 143);
}

/// A SIGINT to the drive alone while its up-front `git fetch` hangs: the
/// drive ends that git itself, removes the ref lock under a swept root, names
/// the other lock the fetch left and exits 130.
#[test]
fn a_sigint_during_the_up_front_fetch_ends_the_drive_and_names_the_lock_left() {
    let world = World::new("sig-fetch");
    let root = world.root.to_str().expect("utf8").to_string();
    let git_dir = world.repo().join(".git");
    let mut drive = world.held_on(
        &["drive", "--all", "--root", &root],
        "",
        Some((
            "*fetch --no-auto-maintenance --prune -q origin*",
            git_dir.to_str().expect("utf8"),
        )),
        &world.root.join("no-sweep.py"),
    );
    // The drive listed the locks before it started the fetch: one that
    // appears while the fetch hangs is one the fetch left.
    std::fs::write(git_dir.join("refs/held.lock"), "").expect("lock");
    let swept = git_dir.join("refs/remotes/origin/x.lock");
    std::fs::create_dir_all(swept.parent().expect("parent")).expect("dir");
    std::fs::write(&swept, "").expect("lock");
    let pids: Vec<i32> = std::fs::read_to_string(world.out.join("hung"))
        .expect("hung")
        .lines()
        .map(|line| line.parse().expect("pid"))
        .collect();
    assert!(
        pids.len() == 1 && alive(pids[0]),
        "one fetch hangs: {pids:?}"
    );

    let signalled = Instant::now();
    drive.signal(libc::SIGINT);
    assert_eq!(drive.exit_code(Duration::from_secs(20)), Some(130));
    // Under the fetch's own backstop, 10 s: the signal ended it.
    let took = signalled.elapsed();
    let said = drive.said();
    eprintln!("drive exited {took:?} after SIGINT");
    assert!(took < Duration::from_secs(5), "{took:?}: {said}");
    // The drive reaps its fetch before it exits.
    assert!(!alive(pids[0]), "git left running: {pids:?}\n{said}");
    let stderr = std::fs::read_to_string(world.out.join("stderr")).expect("stderr");
    let named = stderr
        .lines()
        .filter(|line| {
            line.starts_with("greenlift: ")
                && line.contains("/alpha: fetch stopped; lock left: ")
                && line.ends_with("/alpha/.git/refs/held.lock (remove it if no git is running)")
        })
        .count();
    assert_eq!(named, 1, "{said}");
    assert!(!swept.exists(), "{said}");
    let removed = stderr
        .lines()
        .filter(|line| line.ends_with("/alpha: removed 1 ref lock(s) the stopped fetch left"))
        .count();
    assert_eq!(removed, 1, "{said}");
    assert!(
        stderr.contains("greenlift: interrupted; nothing more was started"),
        "{said}"
    );
    assert!(!said.contains("fetch failed"), "{said}");
    assert!(!said.contains("--no-fetch"), "{said}");
    assert!(!said.contains("launched "), "{said}");
    assert_eq!(world.launch_files(), 0, "{said}");
}

/// An `ssh` that does on SIGINT what OpenSSH does: it catches it, leaves the
/// marker `ssh-interrupted` and exits 255. It ignores SIGHUP, which the drive,
/// its session's leader, may bring on the group by exiting before the marker
/// is written. The foreground child writes the script's pid, so that it exists
/// when the `^C` is typed: a shell signalled before its child exists runs the
/// trap only once that child ends. The child then sleeps 30 s at most.
const INTERRUPTIBLE_SSH: &str = r#"trap '' HUP
trap ': > "$FAKE_DIR/ssh-interrupted"; exit 255' INT
sh -c 'echo $PPID > "$FAKE_DIR/hung"; exec sleep 30'
exit 1
"#;

/// A `git` whose command matching `$FAKE_STUCK` fails at once and leaves a
/// child that holds its stderr, at most 30 s, its pid in `holder`.
const LEAKING_GIT: &str = r#"case "$*" in
  $FAKE_STUCK)
    if mkdir "$FAKE_DIR/taken" 2>/dev/null; then
      trap '' HUP INT
      sleep 30 >/dev/null </dev/null &
      echo $! > "$FAKE_DIR/holder"
      echo $$ > "$FAKE_DIR/hung"
      exit 1
    fi ;;
esac
exec "$REAL_GIT" "$@"
"#;

/// A `git` whose command matching `$FAKE_STUCK` leaves a process that holds
/// its stdout and stderr from a group of its own, at most 30 s, its pid in
/// `holder`. Then it writes its own pid to `hung` and stays, at most 60 s.
const ESCAPING_GIT: &str = r#"case "$*" in
  $FAKE_STUCK)
    if mkdir "$FAKE_DIR/taken" 2>/dev/null; then
      trap '' HUP INT
      perl -e '$SIG{HUP} = $SIG{INT} = "IGNORE"; setpgrp(0, 0) or die;
        open my $file, ">", "$ARGV[0].new" or die; print $file "$$\n"; close $file;
        rename "$ARGV[0].new", $ARGV[0] or die; sleep 30' "$FAKE_DIR/holder" &
      tries=0
      while [ ! -e "$FAKE_DIR/holder" ] && [ -d "$FAKE_DIR" ] && [ "$tries" -lt 600 ]; do
        tries=$((tries + 1))
        sleep 0.05
      done
      [ -e "$FAKE_DIR/holder" ] || exit 1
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

/// Types a Ctrl-C at a drive's terminal while its `git` matching `stuck` hangs
/// under `script`, then, once `between` returns, a second one. The drive
/// must end and leave that `git` dead.
fn a_second_ctrl_c_leaves_no_git(
    tag: &str,
    script: &str,
    stuck: &str,
    between: impl FnOnce(&mut Transcript, &Path),
) -> (std::process::ExitStatus, Duration, String) {
    let world = World::new(tag);
    let real = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .expect("git on PATH");
    shell_script(&world.bin_dir.join("git"), script);

    let mut command = world.command(&["drive", "--all", "--root"]);
    command
        .arg(&world.root)
        .env("HOME", &world.root)
        .env("REAL_GIT", real)
        .env("FAKE_STUCK", stuck)
        .stdout(std::fs::File::create(world.out.join("stdout")).expect("output"));
    pty::second_ctrl_c(command, &world.out, between)
}

/// The load's fetch, asked with SIGTERM by the first Ctrl-C and still running:
/// the second one kills it without the 2 s grace, and the drive ends after it.
#[test]
fn a_second_ctrl_c_during_the_load_s_fetch_leaves_no_git() {
    let (status, took, seen) = a_second_ctrl_c_leaves_no_git(
        "tty-twice-fetch",
        STUCK_GIT,
        "*fetch --no-auto-maintenance --prune -q origin",
        |terminal, out| {
            let asked = out.join("asked");
            terminal.wait_for("SIGTERM of the fetch", Duration::from_secs(5), |_| {
                asked.exists()
            });
        },
    );
    assert_eq!(status.code(), Some(130), "{status:?}: {seen:?}");
    eprintln!("from the second Ctrl-C to the exit: {took:?}");
    assert!(took < Duration::from_millis(1500), "{took:?}: {seen:?}");
}

/// A fetch that failed by itself while something holds its stderr: the drive
/// waits for that text, and the second Ctrl-C ends the wait at once, without
/// the 2 s the first one leaves it.
#[test]
fn a_second_ctrl_c_ends_the_wait_for_a_failed_fetch_s_stderr() {
    let mut holder = None;
    let (status, took, seen) = a_second_ctrl_c_leaves_no_git(
        "tty-twice-stderr",
        LEAKING_GIT,
        "*fetch --no-auto-maintenance --prune -q origin",
        |_, out| {
            holder = std::fs::read_to_string(out.join("holder"))
                .ok()
                .and_then(|pid| pid.trim().parse::<i32>().ok())
                .map(StuckGit);
            std::thread::sleep(Duration::from_millis(100));
        },
    );
    assert!(holder.is_some(), "no holder of the stderr: {seen:?}");
    assert_eq!(status.code(), Some(130), "{status:?}: {seen:?}");
    assert!(took < Duration::from_millis(1500), "{took:?}: {seen:?}");
}

/// Another git of the load, in a group of its own, which no Ctrl-C reaches:
/// the second one comes before the wait has killed it. 2 ms is under the
/// wait's 20 ms pace, so most runs land in that window. A run that misses it
/// types the second one after the read ended, which may end the drive by the
/// signal: only the git is asserted.
#[test]
fn a_second_ctrl_c_during_a_load_read_leaves_no_git() {
    a_second_ctrl_c_leaves_no_git("tty-twice-read", STUCK_GIT, "*for-each-ref*", |_, _| {
        std::thread::sleep(Duration::from_millis(2));
    });
}

/// A load read whose output a process outside its group still holds once the
/// read is killed: the second Ctrl-C ends the wait for that output, and the
/// drive ends while the holder lives on.
#[test]
fn a_second_ctrl_c_ends_the_wait_for_a_killed_read_s_output() {
    let mut holder = None;
    let (status, took, seen) = a_second_ctrl_c_leaves_no_git(
        "tty-twice-holder",
        ESCAPING_GIT,
        "*for-each-ref*",
        |terminal, out| {
            let pid = |name: &str| {
                std::fs::read_to_string(out.join(name))
                    .ok()
                    .and_then(|pid| pid.trim().parse::<i32>().ok())
            };
            holder = pid("holder").map(StuckGit);
            let git = pid("hung").expect("the git hung");
            terminal.wait_for("death of the git", Duration::from_secs(5), |_| !alive(git));
        },
    );
    let holder = holder.expect("a holder of the output");
    assert_eq!(status.code(), Some(130), "{status:?}: {seen:?}");
    eprintln!("from the second Ctrl-C to the exit: {took:?}");
    assert!(took < Duration::from_millis(1500), "{took:?}: {seen:?}");
    assert!(
        alive(holder.0),
        "the holder ended before the drive: {seen:?}"
    );
}

/// A Ctrl-C typed at the drive's terminal while its `git fetch` talks to an
/// ssh that exits 255 on it: the drive says it was interrupted and names no
/// failed fetch.
#[test]
fn a_terminal_ctrl_c_during_an_ssh_fetch_says_only_interrupted() {
    use std::os::unix::process::CommandExt;
    let world = World::new("tty-fetch");
    git(
        &world.repo(),
        &[
            "remote",
            "set-url",
            "origin",
            "ssh://example.invalid/alpha.git",
        ],
    );
    let ssh = world.bin_dir.join("ssh");
    shell_script(&ssh, INTERRUPTIBLE_SSH);

    let (master, slave) = greenlift_core::procs::open_test_pty();
    let mut terminal = Transcript::new(master);
    let mut command = world.command(&["drive", "--all", "--root"]);
    command
        .arg(&world.root)
        .env("HOME", &world.root)
        .stdin(Stdio::from(slave.try_clone().expect("dup")))
        .stdout(std::fs::File::create(world.out.join("stdout")).expect("output"))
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
    let mut drive = Held {
        child: command.spawn().expect("greenlift runs"),
        out: world.out.clone(),
    };
    // Declared after `drive`, so dropped before it: the group is killed
    // before `Held` kills and reaps the leader.
    let _group = GroupOnFailure(i32::try_from(drive.child.id()).expect("pid"));
    drop(command); // the test's ends of the slave

    let mut ssh_pid = None;
    terminal.wait_for(
        "hung ssh and fetching line",
        Duration::from_secs(60),
        |seen| {
            ssh_pid = std::fs::read_to_string(world.out.join("hung"))
                .ok()
                .and_then(|pid| pid.strip_suffix('\n')?.parse::<i32>().ok());
            ssh_pid.is_some() && seen.contains("greenlift: fetching alpha (--no-fetch skips)")
        },
    );
    let ssh_pid = ssh_pid.expect("waited for");

    terminal.type_byte(0x03);
    let mut status = None;
    terminal.wait_for("exit of the drive", Duration::from_secs(10), |_| {
        status = drive.child.try_wait().expect("wait");
        status.is_some()
    });
    let status = status.expect("waited for");
    let seen = terminal.drain();
    assert_eq!(status.code(), Some(130), "{status:?}: {seen:?}");

    terminal.wait_for("interrupted line", Duration::from_secs(5), |seen| {
        seen.contains("greenlift: interrupted; nothing more was started")
    });
    // The whole group was signalled, not the drive alone.
    let marker = world.out.join("ssh-interrupted");
    terminal.wait_for("marker of the ssh's trap", Duration::from_secs(5), |_| {
        marker.exists()
    });
    // The drive waits for git only.
    terminal.wait_for("end of the ssh", Duration::from_secs(5), |_| {
        !alive(ssh_pid)
    });

    let seen = terminal.drain();
    let (before, after) = seen
        .split_once("^C")
        .unwrap_or_else(|| panic!("no ^C echoed: {seen:?}"));
    assert!(
        before.contains("greenlift: fetching alpha (--no-fetch skips)"),
        "{seen:?}"
    );
    assert_eq!(
        after.trim(),
        "greenlift: interrupted; nothing more was started",
        "{seen:?}"
    );
    // A person at the terminal reads stdout there too.
    let printed = std::fs::read_to_string(world.out.join("stdout")).expect("stdout");
    assert!(!printed.contains("fetch failed"), "{printed:?}: {seen:?}");
    assert!(!printed.contains("--no-fetch"), "{printed:?}: {seen:?}");
}

/// How the hung checkouts sit under the root.
#[derive(Clone, Copy)]
enum HungAs {
    /// Symlinks, which the drive's list of repositories leaves out.
    Symlinks,
    /// Plain directories, which that list reads too.
    Directories,
}

/// Every git `capacity` started, at least one, was told by the drive pass that
/// `h1`, `h2` and `h3` could not be read. Returns the two lists of one of them,
/// as logged.
fn capacity_was_told_the_hung_checkouts(world: &World) -> [String; 2] {
    let hung = ["h1", "h2", "h3"]
        .map(|name| std::fs::canonicalize(world.root.join(name)).expect("hung checkout"));
    let log = std::fs::read_to_string(world.out.join("told.log")).expect("told log");
    let told: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("programme capacity"))
        .collect();
    assert!(!told.is_empty(), "no git from capacity: {log}");
    let mut lists = [String::new(), String::new()];
    for line in told {
        let [_, pass, timed_out, not_read] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("four fields: {line}");
        };
        // Without the pass's mark, `capacity` ignores the list.
        assert_eq!(pass, "1", "{line}");
        let unread: Vec<PathBuf> = [timed_out, not_read]
            .iter()
            .flat_map(|list| list.split(':'))
            .map(|entry| PathBuf::from(entry.replace("%3A", ":").replace("%25", "%")))
            .collect();
        for checkout in &hung {
            assert!(unread.contains(checkout), "capacity not told: {line}");
        }
        lists = [timed_out.to_string(), not_read.to_string()];
    }
    lists
}

/// A drive that starts `t3`: its `claim` and `launch` children resolve `t1`'s
/// and `t2`'s causes too, and ask no checkout the pass could not read, so each
/// hung one is asked once, by the pass: by its list of repositories when they
/// are plain directories, which reads origins through the pass's gate. The
/// `capacity` child resolves no repository name, so that it was told of the
/// hung ones is checked too. A healthy checkout `z1`, never listed and sorting
/// after them, is still read by the list side by side with the hung ones: with
/// plain directories there are nine of those, more than the listing once read
/// at a time, and the pass names them all as timed out, none as not read.
/// The symlinks' targets sit under a directory named with `:`, the lists'
/// separator; a `claim` told those lists names the checkout there and starts
/// no read at it.
fn a_passs_children_ask_no_hung_checkout_again(hung_as: HungAs) {
    let world = world_with_hung_origins(match hung_as {
        HungAs::Symlinks => "origins-children",
        HungAs::Directories => "origins-children-dirs",
    });
    let hung_names: &[&str] = match hung_as {
        HungAs::Symlinks => &["h1", "h2", "h3"],
        HungAs::Directories => &["h1", "h2", "h3", "h4", "h5", "h6", "h7", "h8", "h9"],
    };
    match hung_as {
        HungAs::Symlinks => {
            let store = world.root.join("st:ore");
            std::fs::create_dir(&store).expect("store");
            for name in hung_names {
                std::fs::rename(world.root.join(name), store.join(name)).expect("move");
                std::os::unix::fs::symlink(store.join(name), world.root.join(name))
                    .expect("symlink");
            }
        }
        // `h1` to `h3` are the world's own.
        HungAs::Directories => {
            for name in &hung_names[3..] {
                let checkout = world.root.join(name);
                std::fs::create_dir_all(&checkout).expect("dir");
                git(&checkout, &["init", "-q"]);
            }
        }
    }
    let healthy = world.root.join("z1");
    std::fs::create_dir_all(&healthy).expect("dir");
    git(&healthy, &["init", "-q"]);
    git(
        &healthy,
        &["remote", "add", "origin", "https://example.invalid/z1.git"],
    );

    let out = world
        .command(&["drive", "--all", "--no-fetch", "--root"])
        .arg(&world.root)
        .current_dir(&world.root)
        .output()
        .expect("greenlift runs");
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains("launched t3"), "{stdout}\n{stderr}");
    world.wait_for_results(1);

    let callers = std::fs::read_to_string(world.out.join("callers.log")).expect("callers log");
    for child in ["capacity", "claim", "launch"] {
        let ran = format!("programme {child}");
        assert!(callers.contains(&ran), "{child} did not run: {callers}");
    }
    let [timed_out, not_read] = capacity_was_told_the_hung_checkouts(&world);
    let log = std::fs::read_to_string(world.out.join("get-url.log")).expect("get-url log");
    let asked = |name: &str| -> Vec<String> {
        log.lines()
            .filter_map(|line| line.split_once('\t'))
            .filter(|(checkout, _)| checkout.ends_with(&format!("/{name}")))
            .map(|(_, caller)| caller.to_string())
            .collect()
    };
    for hung in hung_names {
        let asked = asked(hung);
        assert_eq!(asked.len(), 1, "{hung}: {log}");
        assert!(asked[0].contains("programme drive"), "{hung}: {log}");
    }
    // The children, separate commands, may read it again: count the pass.
    let by_the_pass = asked("z1")
        .iter()
        .filter(|caller| caller.contains("programme drive"))
        .count();
    assert_eq!(by_the_pass, 1, "z1: {log}");
    let list =
        std::fs::read_to_string(world.state.join("orchestrator/repos.json")).expect("the list");
    let z1 = std::fs::canonicalize(&healthy).expect("z1");
    assert!(list.contains(z1.to_str().expect("utf8")), "{list}");
    if let HungAs::Directories = hung_as {
        let stopped: Vec<&str> = stderr
            .lines()
            .filter(|line| line.contains("origin reads stopped"))
            .collect();
        assert_eq!(stopped.len(), 1, "{stderr}");
        assert!(stopped[0].contains("timed out: "), "{stderr}");
        assert!(stopped[0].contains(", and 6 more; others"), "{stderr}");
        assert!(!stopped[0].contains("not read: "), "{stderr}");
    }
    if let HungAs::Symlinks = hung_as {
        a_claim_told_these_lists_starts_no_read_there(&world, &timed_out, &not_read);
    }
}

/// A `claim` of the held `t1` that a pass tells `timed_out` and `not_read`.
/// `t1` is given a repository only an origin names, which a claim must resolve
/// and refuses on while a checkout is unread.
fn a_claim_told_these_lists_starts_no_read_there(world: &World, timed_out: &str, not_read: &str) {
    let hung_reads = || {
        std::fs::read_to_string(world.out.join("get-url.log"))
            .expect("get-url log")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .filter(|(checkout, _)| {
                ["/h1", "/h2", "/h3"]
                    .iter()
                    .any(|hung| checkout.ends_with(hung))
            })
            .count()
    };
    let t1 = world.map_dir().join("t1.md");
    let held = std::fs::read_to_string(&t1)
        .expect("t1")
        .replace("blocked_by = []\n", "blocked_by = []\nrepos = [\"beta\"]\n");
    std::fs::write(&t1, held).expect("t1");
    git(&world.repo(), &["commit", "-q", "-am", "t1 works in beta"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let before = hung_reads();
    let claim = world
        .command(&["claim", "p", "t1", "--session", "sess-told"])
        .env("GREENLIFT_DRIVE_PASS", "1")
        .env("GREENLIFT_ORIGIN_TIMED_OUT", timed_out)
        .env("GREENLIFT_ORIGIN_NOT_READ", not_read)
        .output()
        .expect("greenlift runs");
    let (stdout, stderr) = (text(&claim.stdout), text(&claim.stderr));
    assert!(!claim.status.success(), "{stdout}\n{stderr}");
    let checkout = std::fs::canonicalize(world.root.join("h1")).expect("hung checkout");
    let checkout = checkout.to_str().expect("utf8");
    assert!(checkout.contains("/st:ore/"), "{checkout}");
    assert!(stderr.contains(checkout), "{checkout}: {stderr}");
    assert_eq!(hung_reads(), before, "{stderr}");
}

#[test]
fn a_passs_children_ask_no_checkout_whose_origin_it_could_not_read() {
    a_passs_children_ask_no_hung_checkout_again(HungAs::Symlinks);
}

#[test]
fn a_drive_asks_each_hung_plain_checkout_once() {
    a_passs_children_ask_no_hung_checkout_again(HungAs::Directories);
}

/// A `gh` whose `main` fails the same job on its two last runs, with no open
/// pull request.
const RED_GH: &str = r#"case "$1 $2" in
  "api "*/jobs*)
    echo '{"jobs":[{"name":"test","status":"completed","conclusion":"failure","run_attempt":1,"steps":[{"status":"completed","conclusion":"failure"}]}]}' ;;
  "api "*/actions/runs*)
    printf '{"workflow_runs":['
    printf '{"id":2,"name":"CI","head_sha":"fedcba9876543210fedcba9876543210fedcba98","run_attempt":1,"status":"completed","conclusion":"failure","created_at":"2026-12-02T00:00:00Z"},'
    printf '{"id":1,"name":"CI","head_sha":"0123456789abcdef0123456789abcdef01234567","run_attempt":1,"status":"completed","conclusion":"failure","created_at":"2026-12-01T00:00:00Z"}]}\n' ;;
  "pr list") echo '[]' ;;
  *) exit 1 ;;
esac
"#;

impl World {
    /// A world whose `origin` reads as GitHub and whose main is red.
    fn red_main(tag: &str) -> Self {
        let world = Self::new(tag);
        git(
            &world.repo(),
            &[
                "remote",
                "set-url",
                "origin",
                "git@github.com:acme/alpha.git",
            ],
        );
        world.script("gh", RED_GH);
        world
    }

    /// A `git` on the world's `PATH` that runs `body` when its arguments
    /// match the shell pattern `pattern`, else the real one.
    fn git_that(&self, pattern: &str, body: &str) {
        let real = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
            .map(|dir| dir.join("git"))
            .find(|git| git.is_file())
            .expect("git on PATH");
        self.script(
            "git",
            &format!(
                "case \"$*\" in\n{pattern}) {body} ;;\nesac\nexec '{}' \"$@\"\n",
                real.display()
            ),
        );
    }

    fn repair_marker(&self) -> Option<String> {
        std::fs::read_to_string(self.state.join("orchestrator/main-ci/acme__alpha.filed")).ok()
    }
}

#[test]
fn a_hung_git_grep_files_no_repair_and_the_next_drive_files_it() {
    let world = World::red_main("red-hang");
    world.git_that("*grep\\ -l\\ *", "exec sleep 60");
    let dir = world.map_dir();
    let started = Instant::now();
    let out = world
        .command(&["drive", "p", "--dir", dir.to_str().expect("utf8")])
        .env("GREENLIFT_DRIVE_READS_WALL_SECS", "20")
        .output()
        .expect("greenlift runs");
    let stderr = text(&out.stderr);
    assert!(started.elapsed() < Duration::from_secs(50), "{stderr}");
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("repair not filed"), "{stderr}");
    assert!(stderr.contains("cut at the main-red check"), "{stderr}");
    assert_eq!(world.repair_marker(), None, "{stderr}");
    assert_eq!(world.runs(), "", "{stderr}");

    std::fs::remove_file(world.bin_dir.join("git")).expect("the real git again");
    let out = world.drive(&[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let marker = world.repair_marker().expect("a marker");
    assert!(marker.starts_with("queued 012345678 "), "{marker}");
    world.wait_for_runs(1);
    world.wait_for_run_exits(1);
}

#[test]
fn a_git_show_that_fails_is_not_read_as_no_repair_ticket() {
    let world = World::red_main("red-show");
    let dir = world.repo().join("docs/programmes/follow-ups");
    std::fs::create_dir_all(&dir).expect("follow-ups");
    std::fs::write(
        dir.join("f1.md"),
        "+++\nstatus = \"open\"\n+++\n# Repair test since 012345678\n",
    )
    .expect("follow-up");
    world.commit("a repair ticket");
    world.git_that(
        "*show\\ origin/main:docs/programmes/follow-ups/*",
        "echo 'fatal: boom' >&2; exit 128",
    );
    let out = world.drive(&[]);
    let stderr = text(&out.stderr);
    assert!(stderr.contains("repair not filed"), "{stderr}");
    assert!(stderr.contains("git show origin/main:"), "{stderr}");
    assert_eq!(world.repair_marker(), None, "{stderr}");
}

#[test]
fn a_round_reads_the_main_ci_of_two_repositories_at_once() {
    let world = World::new("ci-ahead");
    let beta = sibling_with_ticket(&world, "beta", "open");
    std::fs::write(beta.join("docs/programmes/q/map.md"), MAP).expect("map");
    git(&beta, &["add", "."]);
    git(&beta, &["commit", "-q", "-m", "map"]);
    git(&beta, &["push", "-q", "origin", "main"]);
    for (repo, name) in [(world.repo(), "alpha"), (beta, "beta")] {
        let url = format!("git@github.com:acme/{name}.git");
        git(&repo, &["remote", "set-url", "origin", &url]);
    }
    // Each read answers once the other has started, and says when it was alone.
    world.script(
        "gh",
        &format!(
            "cd '{}' || exit 1\n\
             case \"$2\" in\n\
             */alpha/*) me=alpha other=beta ;;\n\
             */beta/*) me=beta other=alpha ;;\n\
             *) exit 1 ;;\nesac\n\
             touch \"in-$me\"\ntries=0\n\
             while [ ! -e \"in-$other\" ]; do\n\
             tries=$((tries + 1))\n\
             [ $tries -gt 250 ] && {{ touch alone; exit 1; }}\n\
             sleep 0.02\ndone\n\
             echo '{{\"workflow_runs\":[]}}'\n",
            world.out.display()
        ),
    );
    let out = world
        .command(&["drive", "--all", "--dry-run", "--no-fetch", "--root"])
        .arg(&world.root)
        .output()
        .expect("greenlift runs");
    let stderr = text(&out.stderr);
    for name in ["in-alpha", "in-beta"] {
        assert!(world.out.join(name).exists(), "{name}: {stderr}");
    }
    assert!(!world.out.join("alone").exists(), "{stderr}");
}

/// A probe target nothing answers on.
fn closed_port() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.local_addr().expect("address").to_string()
}

impl World {
    /// One pass with the API gate probing `target`.
    fn gated(&self, target: &str, extra: &[&str]) -> Output {
        let dir = self.map_dir();
        let mut command = self.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
        command.args(extra).env("GREENLIFT_API_PROBE", target);
        command.output().expect("greenlift runs")
    }

    /// The one programme's `pass.log`.
    fn pass_log(&self) -> String {
        std::fs::read_dir(self.state.join("drive"))
            .expect("drive dir")
            .flatten()
            .find_map(|entry| std::fs::read_to_string(entry.path().join("pass.log")).ok())
            .expect("a pass.log")
    }

    fn outage_file(&self) -> PathBuf {
        self.state.join("orchestrator/outage.json")
    }

    /// Ends the gate's wait, so the next pass probes.
    fn end_the_wait(&self) {
        let text = std::fs::read_to_string(self.outage_file()).expect("outage.json");
        let mut outage: Value = serde_json::from_str(&text).expect("json");
        outage["tripped"]["retry_at_ms"] = serde_json::json!(0);
        std::fs::write(self.outage_file(), outage.to_string()).expect("outage.json");
    }

    /// Puts every launch two days back, so a parked head reads as idle.
    fn age_launches(&self) {
        for entry in std::fs::read_dir(self.state.join("launches"))
            .expect("launches")
            .flatten()
        {
            let path = entry.path();
            if !path.to_string_lossy().ends_with(".launch.json") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("record");
            let mut record: Value = serde_json::from_str(&text).expect("json");
            let at = record["launched_at"].as_i64().expect("launched_at");
            record["launched_at"] = serde_json::json!(at - 2 * 24 * 3600);
            std::fs::write(&path, record.to_string()).expect("record");
        }
    }

    /// Ticket sessions of a first pass that all fail to reach the API.
    fn cut_off(&self) {
        let dir = self.map_dir();
        let mut command = self.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
        command.env("FAKE_TICKET_NET", "1");
        assert!(command.output().expect("runs").status.success());
        self.wait_for_results(3);
    }

    /// Commits `text` as ticket `id` and pushes it.
    fn rewrite_ticket(&self, id: &str, text: &str) {
        std::fs::write(self.map_dir().join(format!("{id}.md")), text).expect("ticket");
        git(&self.repo(), &["commit", "-q", "-am", "rewrite"]);
        git(&self.repo(), &["push", "-q", "origin", "main"]);
    }
}

fn started_tiers(out: &Output) -> Vec<(String, String)> {
    let report: Value = serde_json::from_slice(&out.stdout).expect("json");
    let mut found = Vec::new();
    let mut walk = vec![&report];
    while let Some(node) = walk.pop() {
        match node {
            Value::Object(map) => {
                if let (Some(id), Some(tier)) = (map.get("id"), map.get("tier")) {
                    found.push((
                        id.as_str().expect("id").to_string(),
                        tier.as_str().expect("tier").to_string(),
                    ));
                }
                walk.extend(map.values());
            }
            Value::Array(items) => walk.extend(items),
            _ => {}
        }
    }
    found.sort();
    found
}

#[test]
fn a_tripped_gate_starts_nothing_and_the_answered_probe_restarts_the_cut_off_tickets() {
    let world = World::new("gate");
    world.cut_off();
    // t1 also stands parked on its branch, idle for long.
    let parked = Command::new("git")
        .current_dir(world.repo())
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "parked"])
        .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00Z")
        .output()
        .expect("git runs");
    git(
        &world.repo(),
        &["branch", "prog/p/t1", text(&parked.stdout).trim()],
    );
    world.age_launches();
    let down = closed_port();

    let held = world.gated(&down, &[]);
    let said = text(&held.stdout);
    assert!(held.status.success(), "{}", text(&held.stderr));
    assert!(said.contains("api unreachable since"), "{said}");
    assert!(said.contains("ENOTFOUND (0 failed probes)"), "{said}");
    assert!(!said.contains("nothing to start"), "{said}");
    assert_eq!(world.runs(), "", "no event run");
    let again = text(&world.gated(&down, &[]).stdout);
    assert!(again.contains("api unreachable since"), "{again}");
    let events =
        std::fs::read_to_string(world.state.join("orchestrator/events.jsonl")).unwrap_or_default();
    assert_eq!(events.matches("\"network_down\"").count(), 1, "{events}");
    assert!(!events.contains("stranded"), "{events}");

    let log = world.pass_log();
    assert!(log.contains("api unreachable since"), "{log}");
    let before = std::fs::read_to_string(world.outage_file()).expect("outage.json");
    let dry = text(&world.gated(&down, &["--dry-run"]).stdout);
    assert!(dry.contains("api unreachable since"), "{dry}");
    world.end_the_wait();
    let due = std::fs::read_to_string(world.outage_file()).expect("outage.json");
    let dry = text(&world.gated(&down, &["--dry-run"]).stdout);
    assert!(dry.contains("probe due"), "{dry}");
    assert_eq!(
        std::fs::read_to_string(world.outage_file()).expect("outage.json"),
        due
    );
    assert_ne!(before, due);
    assert_eq!(world.pass_log(), log, "a dry run writes no pass.log line");

    // t2 is put off, so its cut-off record stays to be read again.
    let later = ticket("open", "", "Two").replacen("+++\n", "+++\ndue = \"2099-01-01\"\n", 1);
    world.rewrite_ticket("t2", &later);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let up = listener.local_addr().expect("address").to_string();
    let answered = world.gated(&up, &["--json"]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    let tier = |id: &str| (id.to_string(), "salvage".to_string());
    assert_eq!(
        started_tiers(&answered),
        [tier("t1"), tier("t3")],
        "{}",
        text(&answered.stdout)
    );
    world.wait_for_results(5);
    let clear = text(&world.gated(&up, &[]).stdout);
    assert!(!clear.contains("api unreachable"), "{clear}");
    let outage = std::fs::read_to_string(world.outage_file()).expect("outage.json");
    let outage: Value = serde_json::from_str(&outage).expect("json");
    assert!(outage["tripped"].is_null(), "{outage}");
}

#[test]
fn a_cut_off_launch_that_ends_otherwise_resets_the_count() {
    let world = World::new("gatereset");
    world.cut_off();
    let down = closed_port();
    world.gated(&down, &[]);
    let state_dir = std::fs::read_dir(world.state.join("drive"))
        .expect("drive dir")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.join("events.json").exists())
        .expect("a store");
    let store = store_of(&state_dir);
    assert_eq!(store["interrupted"]["t1"]["count"], 1);
    let session = store["interrupted"]["t1"]["session"]
        .as_str()
        .expect("session");
    let result_path = world.state.join("launches").join(format!("{session}.json"));
    std::fs::write(result_path, r#"{"is_error":false,"result":"DONE 1"}"#).expect("result");
    world.gated(&down, &[]);
    assert!(store_of(&state_dir)["interrupted"]["t1"].is_null());
    assert_eq!(store_of(&state_dir)["interrupted"]["t2"]["count"], 1);
}

#[test]
fn a_gate_that_cannot_be_locked_starts_nothing_and_says_so() {
    let world = World::new("gatelock");
    std::fs::create_dir_all(world.state.join("orchestrator/outage.lock")).expect("lock dir");
    let out = world.gated(&closed_port(), &["--json"]);
    let said = text(&out.stdout);
    assert!(said.contains("starting nothing this pass"), "{said}");
    assert_eq!(started_tiers(&out), [], "{said}");
    assert!(world.pass_log().contains("starting nothing this pass"));
}

#[test]
fn a_dead_event_run_waits_for_the_probe_and_retries_in_the_pass_that_answers() {
    let world = World::new("gaterun");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = net_dead_t1(&world, 2, 0);

    let held = text(&world.gated(&closed_port(), &[]).stdout);
    assert!(
        held.contains("retrying once the API answers, attempts kept"),
        "{held}"
    );
    assert!(!held.contains("starting another"), "{held}");
    assert_eq!(world.runs(), "", "no event run");

    world.end_the_wait();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let up = listener.local_addr().expect("address").to_string();
    let answered = text(&world.gated(&up, &[]).stdout);
    assert!(answered.contains("api reachable again"), "{answered}");
    assert!(answered.contains("starting another"), "{answered}");
    assert_eq!(store_of(&state_dir)["events"][&t1]["attempts"], 2);
}

#[test]
fn the_twenty_fifth_cut_off_session_gets_an_ended_event() {
    let world = World::new("gate25");
    world.cut_off();
    edit_store(&world, |store| {
        store["interrupted"] = serde_json::json!({"t1": {"session": "earlier", "count": 24}});
    });
    world.gated(&closed_port(), &[]);
    let state_dir = std::fs::read_dir(world.state.join("drive"))
        .expect("drive dir")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.join("events.json").exists())
        .expect("a store");
    assert_eq!(store_of(&state_dir)["interrupted"]["t1"]["count"], 25);
    world.end_the_wait();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let up = listener.local_addr().expect("address").to_string();
    let answered = world.gated(&up, &["--json"]);
    let ids: Vec<String> = started_tiers(&answered)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert!(!ids.contains(&"t1".to_string()), "{ids:?}");
    world.wait_for_runs(1);
    assert!(world.runs().contains("ended"), "{}", world.runs());
}

fn held_events(world: &World, kind: &str) -> Vec<Value> {
    std::fs::read_to_string(world.state.join("orchestrator/events.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|event| event["kind"] == kind)
        .collect()
}

fn counted_hold(event: &str) -> Value {
    serde_json::json!({"event": event, "reason": "HELD needs sudo", "own": true,
        "at": 1000, "counts": true})
}

/// The session of the launch whose result says `said`.
fn launch_saying(world: &World, said: &str) -> String {
    std::fs::read_dir(world.state.join("launches"))
        .expect("launches")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|x| x == "json"))
        .find(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains(said)))
        .and_then(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
        .expect("the launch's result")
}

fn rewrite_report(world: &World, session: &str, from: &str, to: &str) {
    let path = world.state.join("launches").join(format!("{session}.json"));
    let said = std::fs::read_to_string(&path).expect("result");
    std::fs::write(&path, said.replace(from, to)).expect("result");
}

/// One pass whose model runs answer `HELD person: a secret`.
fn held_pass(world: &World) {
    let dir = world.map_dir();
    let out = world
        .command(&["drive", "p", "--dir", dir.to_str().expect("utf8")])
        .env("FAKE_HELD_RUNS", "1")
        .output()
        .expect("greenlift runs");
    assert!(out.status.success(), "{}", text(&out.stderr));
}

#[test]
fn a_held_ticket_names_its_scrubbed_reason_and_the_third_hold_bounces_it() {
    let world = World::new("hold-reason");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let t3 = launch_saying(&world, "HELD needs a secret");
    let token = format!("ghp_{}", "a1".repeat(12));
    rewrite_report(
        &world,
        &t3,
        "HELD needs a secret",
        &format!("HELD needs a secret token={token}"),
    );
    // Two earlier holds of t3: this launch is the third.
    edit_store(&world, |store| {
        store["holds"]["t3"] = serde_json::json!({
            "records": [counted_hold("a"), counted_hold("b")]
        });
    });
    held_pass(&world);
    world.wait_for_run_exits(2);
    held_pass(&world);
    held_pass(&world);

    let bounced = held_events(&world, "ticket_bounced");
    assert_eq!(bounced.len(), 1, "{bounced:?}");
    let reasons: Vec<&str> = bounced[0]["holds"]
        .as_array()
        .expect("holds")
        .iter()
        .filter_map(|hold| hold["reason"].as_str())
        .collect();
    assert_eq!(reasons.len(), 3, "{bounced:?}");
    assert_eq!(reasons[..2], ["HELD needs sudo"; 2]);
    assert!(
        reasons[2].starts_with("HELD needs a secret token="),
        "{reasons:?}"
    );
    assert_eq!(bounced[0]["event"], t3.as_str());
    assert_eq!(
        bounced[0]["rearm"],
        "greenlift programme rearm p --held --ticket t3"
    );
    let held = held_events(&world, "ticket_held");
    let line = held
        .iter()
        .find(|event| event["ticket"] == "t3")
        .expect("t3 held");
    assert_eq!(line["class"], "secret", "{line}");
    assert_eq!(line["bounced"], true, "{line}");
    let reason = line["reason"].as_str().expect("reason");
    assert!(reason.starts_with("HELD needs a secret token="), "{reason}");
    assert!(!format!("{held:?}{bounced:?}").contains(&token));
}

#[test]
fn a_waiting_report_and_a_held_on_ticket_add_no_counted_hold() {
    let world = World::new("hold-exempt");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let t3 = launch_saying(&world, "HELD needs a secret");
    rewrite_report(&world, &t3, "HELD needs a secret", "HELD wait: CI pending");
    let t2 = ticket("open", "", "Two").replace("+++\n#", "held_on = [\"alpha:p/t4\"]\n+++\n#");
    std::fs::write(world.map_dir().join("t2.md"), t2).expect("ticket");
    git(&world.repo(), &["commit", "-qam", "hold t2"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    held_pass(&world);
    let state_dir = t1_launch(&world).1;
    let store = store_of(&state_dir);
    for ticket in ["t2", "t3"] {
        let records = store["holds"][ticket]["records"]
            .as_array()
            .unwrap_or_else(|| panic!("{ticket}: {store}"));
        assert_eq!(records.len(), 1, "{ticket}: {store}");
        assert_eq!(records[0]["counts"], false, "{ticket}: {store}");
    }
}

#[test]
fn a_hold_whose_named_cause_has_closed_counts() {
    let world = World::new("hold-lifted");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let cause = ticket("closed", "", "Cause");
    std::fs::write(world.map_dir().join("t9.md"), cause).expect("cause");
    let t3 = ticket("open", "", "Three").replace("+++\n#", "held_on = [\"alpha:p/t9\"]\n+++\n#");
    std::fs::write(world.map_dir().join("t3.md"), t3).expect("ticket");
    git(&world.repo(), &["add", "-A"]);
    git(&world.repo(), &["commit", "-qm", "lifted hold"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    held_pass(&world);
    let store = store_of(&t1_launch(&world).1);
    assert_eq!(
        store["holds"]["t3"]["records"][0]["counts"], true,
        "{store}"
    );
}

#[test]
fn a_size_handoff_counts_no_hold_and_a_launch_judged_before_records_none() {
    let world = World::new("hold-handoff");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let t3 = launch_saying(&world, "HELD needs a secret");
    rewrite_report(
        &world,
        &t3,
        "HELD needs a secret",
        "mid-phase\\nsafe to /clear; next: `resume`",
    );
    let (t1, state_dir) = t1_launch(&world);
    // t1's launch ended held, has its event already, and no hold record.
    rewrite_report(&world, &t1, "DONE 11", "HELD needs sudo");
    edit_store(&world, |store| {
        store["events"][&t1] = serde_json::json!({
            "session": "00000000-0000-4000-8000-0000000000ef", "state": "started",
            "kind": "held", "ticket": "t1", "started_at": 1000, "pid": null,
            "process_start": null, "emitted": true
        });
    });
    held_pass(&world);
    let store = store_of(&state_dir);
    assert_eq!(
        store["holds"]["t3"]["records"][0]["counts"], false,
        "{store}"
    );
    assert!(store["holds"]["t1"].is_null(), "{store}");
}

#[test]
fn a_bounced_ticket_starts_nothing_until_rearmed_and_its_failed_page_is_retried() {
    let world = World::new("bounced");
    let dir = world.map_dir();
    let dir = dir.to_str().expect("utf8");
    assert!(world.drive(&[]).status.success());
    world.wait_for_results(3);
    let (t1, state_dir) = t1_launch(&world);
    // A held launch: a release covers it, so the walk may start t1 again.
    rewrite_report(&world, &t1, "DONE 11", "HELD needs sudo");
    // The append of `ticket_bounced` fails: the log's path is a directory.
    let log = world.state.join("orchestrator/events.jsonl");
    if log.exists() {
        std::fs::remove_file(&log).expect("old log");
    }
    std::fs::create_dir_all(&log).expect("blocked log");
    edit_store(&world, |store| {
        store["holds"]["t1"] = serde_json::json!({
            "records": [counted_hold("a"), counted_hold("b"), counted_hold("c")]
        });
        // Released, so only the bounce keeps it from the walk.
        store["released"]["t1"] = 4_000_000_000_i64.into();
    });
    let pass = world.drive(&[]);
    assert!(
        !text(&pass.stdout).contains("launched t1"),
        "{}",
        text(&pass.stdout)
    );
    let relaunch = ["relaunch", "p", "t1", "--dir", dir, "--session", "s"];
    let refused = world.run(&relaunch);
    assert_eq!(refused.status.code(), Some(8), "{}", text(&refused.stderr));
    let facts: Value = serde_json::from_str(&text(&refused.stdout)).expect("one json line");
    assert_eq!(facts["stopped"], "bounced");
    assert!(
        text(&refused.stderr).contains("next: greenlift programme rearm p --held --ticket t1"),
        "{}",
        text(&refused.stderr)
    );
    let claim = |session: &str| {
        world
            .command(&["claim", "p", "t1", "--dir", dir])
            .env("CLAUDE_CODE_SESSION_ID", session)
            .env("GREENLIFT_DRIVE_PASS", "1")
            .output()
            .expect("greenlift runs")
    };
    let held = claim("s");
    assert!(held.status.success(), "{}", text(&held.stderr));
    let launch = world
        .command(&["launch", "p", "t1", "--dir", dir, "--driver", "s"])
        .env("GREENLIFT_DRIVE_PASS", "1")
        .output()
        .expect("greenlift runs");
    assert_eq!(launch.status.code(), Some(8), "{}", text(&launch.stderr));
    // The refusal gave the claim back: another session can take the ticket.
    let free = claim("other");
    assert!(free.status.success(), "{}", text(&free.stderr));
    let released = world.run(&["release", "p", "t1", "--session", "other"]);
    assert!(released.status.success(), "{}", text(&released.stderr));

    std::fs::remove_dir(&log).expect("unblock");
    let pass = world.drive(&[]);
    assert!(
        text(&pass.stdout).contains("t1 bounced (held 3 times); next: greenlift programme rearm p"),
        "{}",
        text(&pass.stdout)
    );
    world.drive(&[]);
    assert_eq!(held_events(&world, "ticket_bounced").len(), 1);

    let store_path = state_dir.join("events.json");
    let good = std::fs::read_to_string(&store_path).expect("store");
    std::fs::write(&store_path, "{").expect("break");
    let unread = world.run(&relaunch);
    assert_eq!(unread.status.code(), Some(1), "{}", text(&unread.stderr));
    std::fs::write(&store_path, good).expect("mend");

    let done = world.run(&["rearm", "p", "--held", "--ticket", "t1"]);
    assert!(
        text(&done.stdout).contains("forgave 3 holds"),
        "{}{}",
        text(&done.stdout),
        text(&done.stderr)
    );
    assert_eq!(store_of(&state_dir)["holds"]["t1"]["paged"], false);
    // Bounced again while released: `--rerun` still forgives.
    edit_store(&world, |store| {
        for record in store["holds"]["t1"]["records"]
            .as_array_mut()
            .expect("records")
        {
            record["counts"] = true.into();
        }
    });
    let rerun = world.run(&["rearm", "p", "--rerun", "--ticket", "t1", "--json"]);
    assert!(rerun.status.success(), "{}", text(&rerun.stderr));
    let envelope: Value = serde_json::from_str(&text(&rerun.stdout)).expect("json");
    assert_eq!(envelope["programmes"][0]["forgiven"], 3, "{envelope}");
    let pass = world.drive(&[]);
    assert!(
        text(&pass.stdout).contains("launched t1"),
        "{}{}",
        text(&pass.stdout),
        text(&pass.stderr)
    );
}

/// The fake `greenbelay`: logs its arguments and where it ran, prints `board.json`.
const BOARD: &str = "echo \"$@\" >> \"$FAKE_DIR/board-calls\"\necho \"$(pwd -P)|$GREENBELAY_PLAN_ROOT\" >> \"$FAKE_DIR/board-env\"\ncat \"$FAKE_DIR/board.json\"\nexit \"${FAKE_BOARD_EXIT:-0}\"\n";

/// The `finish` event of a stranded branch asks the real board and the real
/// claim store before it would start.
#[test]
fn a_finish_run_starts_only_when_the_board_and_the_claims_say_gone() {
    let world = World::new("finish-owner");
    let script = world.bin_dir.join("greenbelay");
    shell_script(&script, BOARD);
    let repo = world.repo();
    let board = serde_json::json!([{
        "path": repo.canonicalize().expect("repo"),
        "worktrees": [{
            "path": null, "branch": "prog/p/t9", "sessions": [],
            "owner": {"state": "gone"}, "pushed": null,
        }],
    }]);
    std::fs::write(world.out.join("board.json"), board.to_string()).expect("board");

    let commit = |status: &str| {
        let file = world.map_dir().join("t9.md");
        std::fs::write(file, ticket(status, "", "Nine")).expect("ticket");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", status]);
        git(&repo, &["push", "-q", "origin", "main"]);
    };
    commit("open");
    git(&repo, &["branch", "prog/p/t9"]);
    let head = git_command(&repo)
        .args(["rev-parse", "prog/p/t9"])
        .output()
        .expect("git runs");
    let head = text(&head.stdout).trim().to_string();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    let now = i64::try_from(now).expect("seconds");
    let mut ledger = Ledger::default();
    let judged = Judged {
        branch: "prog/p/t9".to_string(),
        class: Class::Unreviewed,
        head,
        pr: None,
    };
    ledger
        .repository("alpha")
        .replace_branches(vec![judged], now);
    ledger.repository("alpha").pass_succeeded(now);
    let orchestrator = world.state.join("orchestrator");
    std::fs::create_dir_all(&orchestrator).expect("orchestrator");
    ledger
        .store(&orchestrator.join("stranded.json"))
        .expect("ledger");

    let dir = world.map_dir();
    let dir = dir.to_str().expect("utf8");
    // A hand claim is refused on a map the tick drives, so it is made while
    // the map has no front matter.
    let map = world.map_dir().join("map.md");
    let undriven = &MAP[MAP.find("# Demo").expect("title")..];
    std::fs::write(&map, undriven).expect("map");
    commit("open");
    let claimed = world.run(&["claim", "p", "t9", "--dir", dir, "--session", "someone"]);
    assert!(claimed.status.success(), "{}", text(&claimed.stderr));
    std::fs::write(&map, MAP).expect("map");
    commit("closed");
    let said = |out: Output| format!("{}{}", text(&out.stdout), text(&out.stderr));

    let held = said(world.drive(&["--dry-run"]));
    assert!(
        held.contains("finish prog/p/t9: not started, its owner is live (ticket claim)"),
        "{held}"
    );
    let released = world.run(&["release", "p", "t9", "--dir", dir, "--session", "someone"]);
    assert!(released.status.success(), "{}", text(&released.stderr));

    let gone = said(world.drive(&["--dry-run"]));
    assert!(gone.contains("would run finish prog/p/t9"), "{gone}");
    let calls = std::fs::read_to_string(world.out.join("board-calls")).expect("calls");
    assert!(calls.contains("board --since 14d --json"), "{calls}");
    assert!(!calls.contains("--repo"), "{calls}");
    let env = std::fs::read_to_string(world.out.join("board-env")).expect("env");
    let (cwd, root) = env
        .lines()
        .next()
        .and_then(|line| line.split_once('|'))
        .expect("both");
    let checkout = repo.canonicalize().expect("repo");
    assert_eq!(Path::new(cwd), checkout);
    assert_eq!(Path::new(root).canonicalize().expect("root"), checkout);

    let mut failing = world.command(&["drive", "p", "--dir", dir, "--dry-run"]);
    let unread = said(failing.env("FAKE_BOARD_EXIT", "7").output().expect("runs"));
    assert!(
        unread.contains("its owner is unknown (greenbelay board exit 7:"),
        "{unread}"
    );
    assert!(!unread.contains("would run finish"), "{unread}");
}

/// The variables of a host with one place for a ticket session.
const ONE_PLACE: [(&str, &str); 2] = [
    ("GREENGATE_HOST_SLOTS", "1"),
    ("GREENLIFT_DRIVE_SESSION_HEADROOM", "0"),
];

const SPENT: (&str, &str) = ("FAKE_T3", "HELD run x budget_exhausted");

impl World {
    fn pass_with(&self, extra: &[&str], envs: &[(&str, &str)]) -> String {
        let dir = self.map_dir();
        let mut command = self.command(&["drive", "p", "--dir", dir.to_str().expect("utf8")]);
        command.args(extra).envs(envs.iter().copied());
        let out = command.output().expect("greenlift runs");
        assert!(out.status.success(), "{}", text(&out.stderr));
        text(&out.stdout)
    }

    /// A pushed `prog/p/<id>` branch with work main does not have.
    fn push_work(&self, id: &str) {
        let repo = self.repo();
        let branch = format!("prog/p/{id}");
        git(&repo, &["checkout", "-q", "-b", &branch]);
        std::fs::write(repo.join(format!("work-{id}")), "work").expect("work");
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "work"]);
        git(&repo, &["push", "-q", "origin", &branch]);
        git(&repo, &["checkout", "-q", "main"]);
    }

    fn merge_work(&self, id: &str) {
        let branch = format!("prog/p/{id}");
        git(&self.repo(), &["merge", "-q", "--no-ff", &branch]);
        git(&self.repo(), &["push", "-q", "origin", "main"]);
        git(&self.repo(), &["fetch", "-q", "origin"]);
    }

    /// `(session, brief)` of every session of ticket `id` started so far.
    fn briefs(&self, id: &str) -> Vec<(String, String)> {
        std::fs::read_dir(&self.out)
            .expect("out")
            .flatten()
            .filter_map(|file| {
                let name = file.file_name().to_string_lossy().into_owned();
                let session = name.strip_prefix("brief-")?.to_string();
                let brief = std::fs::read_to_string(file.path()).ok()?;
                brief
                    .contains(&format!("Do ticket {id} "))
                    .then_some((session, brief))
            })
            .collect()
    }

    fn salvaged_lines(&self) -> Vec<Value> {
        std::fs::read_to_string(self.state.join("orchestrator/events.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|line| line["kind"] == "ticket_salvaged")
            .collect()
    }
}

/// The three first sessions ended, t3 as `say` says.
fn ended_world(tag: &str, say: (&str, &str)) -> World {
    let world = World::new(tag);
    world.pass_with(&[], &[say]);
    world.wait_for_results(3);
    world
}

#[test]
fn a_spent_run_restarts_on_its_branch_ahead_of_the_factory_and_is_judged_when_held_again() {
    let held = (
        "FAKE_T3",
        "hold: add the missing test\\nHELD run x budget_exhausted",
    );
    let world = ended_world("salvage", held);
    world.push_work("t3");
    let factory = ticket("open", "", "Five").replace("+++\n# ", "lane = \"factory\"\n+++\n# ");
    std::fs::write(world.map_dir().join("t5.md"), factory).expect("t5");
    world.commit("t5");
    let (first, first_brief) = world.briefs("t3").remove(0);
    let resume = "continue from it and do not start the ticket again";
    for absent in ["earlier session", "<previous-report>", resume] {
        assert!(!first_brief.contains(absent), "{absent}: {first_brief}");
    }

    // A dry run releases no claim, so it asks a host with room.
    let dry = world.pass_with(&["--dry-run"], &[]);
    assert!(dry.contains("salvage t3: starts from its branch"), "{dry}");
    assert!(dry.contains("would launch t3 (salvage)"), "{dry}");
    assert!(world.salvaged_lines().is_empty(), "{dry}");
    let stored = std::fs::read_dir(world.state.join("drive"))
        .expect("drive")
        .flatten()
        .filter_map(|dir| std::fs::read_to_string(dir.path().join("events.json")).ok())
        .any(|store| store.contains("t3"));
    assert!(!stored, "{dry}");

    // The restarted session reports the same hold: only the count differs.
    let said = world.pass_with(&[], &[ONE_PLACE[0], ONE_PLACE[1], held]);
    assert!(said.contains("launched t3 "), "{said}");
    assert!(!said.contains("launched t5"), "{said}");
    assert!(!said.contains("event held t3"), "{said}");
    let line = "salvage t3: starts from its branch when a place is free; held: HELD run x";
    assert!(said.contains(line), "{said}");
    let salvaged = world.salvaged_lines();
    assert_eq!(salvaged.len(), 1, "{salvaged:?}");
    assert_eq!(salvaged[0]["session"], first.as_str());

    world.wait_for_results(4);
    let restarted = world.briefs("t3");
    let (_, brief) = restarted
        .iter()
        .find(|(session, _)| *session != first)
        .expect("the restarted brief");
    assert!(brief.contains(&format!("{first}.json")), "{brief}");
    let report = "<previous-report>\nstuck\nhold: add the missing test\n\
HELD run x budget_exhausted\n</previous-report>";
    assert!(brief.contains(report), "{brief}");
    assert!(brief.contains(resume), "{brief}");

    // Held again: the second counted hold is judged.
    let again = world.pass_with(&[], &[]);
    assert!(again.contains("event held t3"), "{again}");
    assert!(!again.contains("launched t3"), "{again}");
}

/// The pass after t3's end, once `arrange` shaped the world, judges it.
fn assert_judged(tag: &str, say: (&str, &str), arrange: impl FnOnce(&World)) {
    let world = ended_world(tag, say);
    arrange(&world);
    let said = world.pass_with(&[], &[]);
    assert!(said.contains("event held t3"), "{tag}: {said}");
    assert!(!said.contains("launched t3"), "{tag}: {said}");
    assert!(!said.contains("salvage t3"), "{tag}: {said}");
    assert!(world.salvaged_lines().is_empty(), "{tag}: {said}");
}

#[test]
fn a_ticket_a_second_session_cannot_settle_is_judged() {
    let pushed = |world: &World| world.push_work("t3");
    assert_judged("s-person", ("FAKE_T3", "HELD person: a secret"), pushed);
    assert_judged("s-second", SPENT, |world| {
        world.push_work("t3");
        // One earlier counted hold, as an older launch left it.
        let dir = std::fs::read_dir(world.state.join("drive"))
            .expect("drive")
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.is_dir())
            .expect("programme state dir");
        let record = serde_json::json!(
            {"event": "earlier", "reason": "HELD x", "at": 1, "counts": true}
        );
        let store = serde_json::json!({"events": {}, "holds": {"t3": {"records": [record]}}});
        std::fs::write(dir.join("events.json"), store.to_string()).expect("seed");
    });
    assert_judged("s-handoff", SPENT, |world| {
        world.push_work("t3");
        let held = format!(
            "{}\n## Handoff\n\nheld: person: pick one\n",
            ticket("open", "", "Three")
        );
        std::fs::write(world.map_dir().join("t3.md"), held).expect("t3");
        world.commit("held");
    });
    assert_judged("s-blocked", SPENT, |world| {
        world.push_work("t3");
        std::fs::write(
            world.map_dir().join("t3.md"),
            ticket("open", "\"t2\"", "Three"),
        )
        .expect("t3");
        world.commit("blocked");
    });
    assert_judged("s-none", SPENT, |_| {});
    assert_judged("s-merged", SPENT, |world| {
        world.push_work("t3");
        world.merge_work("t3");
    });
}

/// Three running ticket sessions, of which t3's then ends with no report on
/// a pushed branch; t1 and t2 still fill a host of one place.
fn crashed_world(tag: &str) -> (World, String) {
    let world = World::new(tag);
    world.pass_with(&[], &[("FAKE_TICKETS", "1")]);
    let deadline = Instant::now() + Duration::from_secs(20);
    while world.briefs("t3").is_empty() {
        assert!(Instant::now() < deadline, "t3 did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    world.push_work("t3");
    let (session, _) = world.briefs("t3").remove(0);
    std::fs::write(world.out.join(format!("end-{session}")), "").expect("end");
    // Its whole answer is on disk, so a test may rewrite it.
    let result_file = world.state.join("launches").join(format!("{session}.json"));
    while !std::fs::read_to_string(&result_file).is_ok_and(|said| said.ends_with("}\n")) {
        assert!(Instant::now() < deadline, "t3 did not end");
        std::thread::sleep(Duration::from_millis(50));
    }
    world.wait_for_results(1);
    (world, session)
}

fn end_the_rest(world: &World) {
    for id in ["t1", "t2"] {
        for (session, _) in world.briefs(id) {
            std::fs::write(world.out.join(format!("end-{session}")), "").expect("end");
        }
    }
    world.wait_for_results(3);
}

#[test]
fn a_full_host_only_delays_a_crashed_ticket_and_says_it_once() {
    let (world, first) = crashed_world("s-full");
    // An empty result file: a crash that answered nothing.
    let result_file = world.state.join("launches").join(format!("{first}.json"));
    std::fs::write(&result_file, "").expect("emptied");
    let mut said = world.pass_with(&[], &ONE_PLACE);
    said.push_str(&world.pass_with(&[], &ONE_PLACE));
    assert!(!said.contains("launched t3"), "{said}");
    assert_eq!(said.matches("salvage t3:").count(), 1, "{said}");
    assert_eq!(world.salvaged_lines().len(), 1, "{said}");
    end_the_rest(&world);
    let later = world.pass_with(&[], &[]);
    assert!(later.contains("launched t3 "), "{later}");
    assert!(!later.contains("salvage t3:"), "{later}");
    assert_eq!(world.salvaged_lines().len(), 1, "{later}");
    world.wait_for_results(4);
    for (session, brief) in world.briefs("t3") {
        assert!(
            !brief.contains("earlier session"),
            "first {first}, {session}: {brief}"
        );
    }
}

impl World {
    /// Starts `drive --all <extra>` over the world's root, both signals at
    /// their default, under a `git` that runs the shell lines `intercept` and
    /// then becomes the real one. A line that hangs writes its pid to
    /// `$FAKE_DIR/hung` first.
    fn signallable_drive(&self, intercept: &str, extra: &[&str]) -> Held {
        use std::os::unix::process::CommandExt;
        let real = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
            .map(|dir| dir.join("git"))
            .find(|git| git.is_file())
            .expect("git on PATH");
        let fake = self.bin_dir.join("git");
        let script = format!("{intercept}\nexec '{}' \"$@\"\n", real.display());
        shell_script(&fake, &script);
        let file = |name: &str| std::fs::File::create(self.out.join(name)).expect("output");
        let mut command = self.command(&["drive", "--all", "--root"]);
        command
            .arg(&self.root)
            .args(extra)
            .current_dir(&self.root)
            .env("HOME", &self.root)
            .stdin(Stdio::null())
            .stdout(file("stdout"))
            .stderr(file("stderr"));
        // SAFETY: `signal` is async-signal-safe, and nothing else runs
        // between the fork and the exec.
        unsafe {
            command.pre_exec(|| {
                libc::signal(libc::SIGINT, libc::SIG_DFL);
                libc::signal(libc::SIGTERM, libc::SIG_DFL);
                Ok(())
            });
        }
        Held {
            child: command.spawn().expect("greenlift runs"),
            out: self.out.clone(),
        }
    }

    /// The lines of the file a fake wrote under `$FAKE_DIR`.
    fn fake_lines(&self, name: &str) -> Vec<String> {
        std::fs::read_to_string(self.out.join(name))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    /// Whether the process whose pid a fake wrote to `name` has ended and
    /// been waited for.
    fn reaped(&self, name: &str) -> bool {
        self.fake_lines(name)
            .first()
            .and_then(|pid| pid.parse::<i32>().ok())
            // SAFETY: `kill` with signal 0 takes plain integers and sends
            // nothing.
            .is_some_and(|pid| unsafe { libc::kill(pid, 0) } != 0)
    }
}

impl Held {
    /// Waits, while the run goes on, until `ready`.
    fn wait_until(&mut self, what: &str, mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !ready() {
            let ended = self.child.try_wait().expect("wait");
            assert!(
                ended.is_none() && Instant::now() < deadline,
                "never {what} ({ended:?}): {}",
                self.said()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits for a hand-run reap to say it took the first signal.
    fn wait_for_the_acknowledgement(&mut self) {
        let stderr = self.out.join("stderr");
        self.wait_until("the signal acknowledged", || {
            std::fs::read_to_string(&stderr)
                .is_ok_and(|said| said.contains("stopping after the step under way"))
        });
    }

    /// Sends SIGINT, expects exit 130 within `limit` and the closing line,
    /// and answers what the run said.
    fn interrupted_within(&mut self, limit: Duration) -> String {
        self.signal(libc::SIGINT);
        self.interrupted_exit(limit)
    }

    /// [`Held::interrupted_within`] for a run already sent SIGINT.
    fn interrupted_exit(&mut self, limit: Duration) -> String {
        assert_eq!(self.exit_code(limit), Some(130), "{}", self.said());
        let said = self.said();
        assert!(
            said.contains("greenlift: interrupted; nothing more was started"),
            "{said}"
        );
        said
    }
}

#[test]
fn a_branch_merged_while_the_ticket_waited_is_judged() {
    let (world, _) = crashed_world("s-late");
    let said = world.pass_with(&[], &ONE_PLACE);
    assert!(said.contains("salvage t3:"), "{said}");
    world.merge_work("t3");
    let later = world.pass_with(&[], &[]);
    assert!(later.contains("event ended t3"), "{later}");
    assert!(!later.contains("launched t3"), "{later}");
}

#[test]
fn a_restart_decided_after_the_hold_was_recorded_is_still_said() {
    let (world, _) = crashed_world("s-later");
    world.pass_with(&[], &ONE_PLACE);
    // As a pass that recorded the hold and could not salvage leaves it.
    edit_store(&world, |store| {
        let record = &mut store["holds"]["t3"]["records"][0];
        record.as_object_mut().expect("record").remove("salvaged");
    });
    let said = world.pass_with(&[], &ONE_PLACE);
    assert!(said.contains("salvage t3:"), "{said}");
}

#[test]
fn a_fetch_that_failed_by_itself_is_named_though_sigint_cut_another() {
    let world = World::new("sig-fetch-mixed");
    sibling_with_ticket(&world, "beta", "open");
    let mut drive = world.signallable_drive(
        "case \"$*\" in\n\
         *'fetch --no-auto-maintenance --prune -q origin'*)\n\
         \x20 case \"$PWD\" in\n\
         \x20 */alpha) echo $$ >> \"$FAKE_DIR/hung\"; exec sleep 60 ;;\n\
         \x20 */beta) echo $$ > \"$FAKE_DIR/failed\"; echo 'fatal: no route' >&2; exit 128 ;;\n\
         \x20 esac ;;\n\
         esac",
        &[],
    );
    drive.wait_until("alpha asked and beta reaped", || {
        world.reaped("failed") && !world.fake_lines("hung").is_empty()
    });

    let said = drive.interrupted_within(Duration::from_secs(10));
    let failed: Vec<&str> = said
        .lines()
        .filter(|line| line.contains("fetch failed"))
        .collect();
    assert_eq!(failed.len(), 1, "{said}");
    assert!(
        failed[0].ends_with("/beta: fetch failed (fatal: no route)"),
        "{said}"
    );
    assert!(!said.contains("--no-fetch"), "{said}");
}

/// What the whole drive does with a queue. A fetch started and stopped at once
/// may log nothing: that none is started is what `load::fetch`'s
/// `a_pending_signal_starts_no_fetch` holds.
#[test]
fn a_sigint_leaves_the_queued_fetches_unstarted() {
    let world = World::new("sig-fetch-queued");
    sibling_with_ticket(&world, "b01", "open");
    for n in 2..=PARALLEL + 3 {
        git(
            &world.root,
            &["clone", "-q", "b01.git", &format!("b{n:02}")],
        );
    }
    let mut drive = world.signallable_drive(
        "case \"$*\" in\n\
         *'fetch --no-auto-maintenance --prune -q origin'*)\n\
         \x20 echo \"$PWD\" >> \"$FAKE_DIR/fetches\"\n\
         \x20 echo $$ >> \"$FAKE_DIR/hung\"; exec sleep 60 ;;\n\
         esac",
        &[],
    );
    // The gate may allow fewer at once than `PARALLEL`: the signal goes once
    // some hang and no other has started for a while.
    let mut seen = (0, Instant::now());
    drive.wait_until("the fetches under way", || {
        let count = world.fake_lines("fetches").len();
        if count != seen.0 {
            seen = (count, Instant::now());
        }
        count >= PARALLEL.min(4) && seen.1.elapsed() >= Duration::from_millis(500)
    });
    let before = world.fake_lines("fetches");

    let said = drive.interrupted_within(Duration::from_secs(5));
    assert_eq!(world.fake_lines("fetches"), before, "{said}");
    assert!(!said.contains("fetch failed"), "{said}");
}

/// The drive blocks past its last signal check until this test writes, so no
/// step depends on how fast the test runs.
#[test]
fn a_list_that_cannot_be_written_is_still_said_under_sigint() {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let world = World::new("sig-list-unreadable");
    let list = world.state.join("orchestrator/repos.json");
    // The origins read precedes the signal check, and the listing reads the
    // file again after it: opening a FIFO waits for a writer.
    let mut drive = world.signallable_drive(
        &format!(
            "case \"$*\" in\n\
             *'--git-dir=.git remote get-url origin'*)\n\
             \x20 mkdir -p '{dir}'; [ -e '{list}' ] || mkfifo '{list}' ;;\n\
             esac",
            dir = list.parent().expect("parent").display(),
            list = list.display(),
        ),
        &["--no-fetch"],
    );
    // Without a reader, a non-blocking open for writing fails (`ENXIO`).
    let mut writer = None;
    drive.wait_until("the listing reading the file", || {
        writer = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&list)
            .ok();
        writer.is_some()
    });

    // The drive reads the list again later, and that open would wait for a
    // writer that is gone: it finds the same text in a plain file.
    let plain = world.out.join("not-json");
    std::fs::write(&plain, "not json").expect("plain");
    std::fs::rename(&plain, &list).expect("rename");

    drive.signal(libc::SIGINT);
    let mut writer = writer.expect("open");
    // `EPIPE` when SIGINT cut the drive's `open` short: tried again, it opened
    // the plain file.
    if let Err(error) = writer.write_all(b"not json") {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe, "{error}");
    }
    drop(writer);
    let said = drive.interrupted_exit(Duration::from_secs(10));
    let failure = format!("greenlift: repositories not listed: {}: ", list.display());
    assert!(said.contains(&failure), "{said}");
}

#[test]
fn a_held_list_lock_is_said_once() {
    let world = World::new("list-locked");
    let orchestrator = world.state.join("orchestrator");
    std::fs::create_dir_all(&orchestrator).expect("orchestrator");
    let _held = LockFile::try_acquire_private(&orchestrator.join("repos.lock"))
        .expect("lock")
        .expect("free");
    let mut drive = world.signallable_drive("", &["--no-fetch"]);

    let exit = drive.exit_code(Duration::from_secs(60));
    let said = drive.said();
    assert_eq!(exit, Some(1), "{said}");
    let waiting = "greenlift: the list of repositories is in use; waiting up to 2 s";
    assert_eq!(said.matches(waiting).count(), 1, "{said}");
    assert!(
        said.contains("greenlift: repositories not listed: ") && said.contains("stayed held"),
        "{said}"
    );
}

/// Signals the drive's pid alone while a fake hangs: it exits `code` within
/// 5 s and no hung process is alive 2 s later.
fn cut_by(held: &mut Held, signal: libc::c_int, code: i32) -> String {
    held.signal(signal);
    let exit = held.exit_code(Duration::from_secs(5));
    let said = held.said();
    assert_eq!(exit, Some(code), "{said}");
    let hung = std::fs::read_to_string(held.out.join("hung")).expect("hung");
    let deadline = Instant::now() + Duration::from_secs(2);
    for pid in hung.lines().map(|line| line.parse::<i32>().expect("pid")) {
        // SAFETY: signal 0 sends nothing.
        while unsafe { libc::kill(pid, 0) } == 0 {
            assert!(Instant::now() < deadline, "{pid} is still alive: {said}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    said
}

/// A fake that records its pid and hangs when its arguments match `pattern`,
/// and else runs `otherwise`.
fn hanging_on(pattern: &str, otherwise: &str) -> String {
    format!(
        "case \"$*\" in\n{pattern}) echo $$ >> \"$FAKE_DIR/hung\"; exec sleep 60 ;;\nesac\n{otherwise}\n"
    )
}

/// Which read of a ship step hangs.
#[derive(Clone, Copy)]
enum ShipRead {
    OriginUrl,
    PullView,
    ForgejoPull,
}

fn a_signal_during_a_hung_ship_read_defers(read: ShipRead, signal: libc::c_int, code: i32) {
    let world = World::clustered(match read {
        ShipRead::OriginUrl => "sig-ship-url",
        ShipRead::PullView => "sig-ship-view",
        ShipRead::ForgejoPull => "sig-ship-curl",
    });
    std::fs::write(world.out.join("ship-exit"), "11").expect("exit");
    world.start_in_cluster();
    // One ask that waits, then aged past the 2 h limit.
    world.pass();
    let path = world.store_path();
    let mut store = store_of(path.parent().expect("programme dir"));
    let ships = store["cluster"]["ships"].as_object_mut().expect("ships");
    assert_eq!(ships.len(), 1, "one ask is recorded");
    let memo = ships.values_mut().next().expect("memo");
    let first_asked = memo["first_asked"].as_i64().expect("first") - 2 * 3600 - 1;
    memo["first_asked"] = first_asked.into();
    memo["last_asked"] = 0.into();
    std::fs::write(&path, store.to_string()).expect("store");
    std::fs::remove_file(world.out.join("ships")).expect("ships");
    if matches!(read, ShipRead::ForgejoPull) {
        git(
            &world.repo(),
            &[
                "remote",
                "set-url",
                "origin",
                "git@git.example.org:acme/alpha.git",
            ],
        );
    }
    let mut asked = String::new();
    match read {
        ShipRead::OriginUrl => {
            asked = world.store_path().to_str().expect("utf8").to_string();
        }
        ShipRead::PullView => {
            world.script("gh", &hanging_on("'pr view'*", "exit 1"));
        }
        ShipRead::ForgejoPull => {
            world.script("curl", &hanging_on("*/pulls/7", "exit 1"));
        }
    }
    let dir = world.map_dir();
    let mut held = world.held_under(
        &["drive", "p", "--dir", dir.to_str().expect("utf8")],
        "",
        None,
        &world.root.join("no-sweep.py"),
        &[("FAKE_HANG_ASKED", &asked)],
    );
    let said = cut_by(&mut held, signal, code);
    assert!(
        said.contains("ship of t1 deferred to the next pass: interrupted"),
        "{said}"
    );
    assert!(!said.contains("not shipped"), "{said}");
    let store = store_of(world.store_path().parent().expect("programme dir"));
    let ships = store["cluster"]["ships"].as_object().expect("ships");
    assert_eq!(ships.len(), 1, "{store}");
    for memo in ships.values() {
        assert_eq!(memo["first_asked"].as_i64(), Some(first_asked), "{store}");
        assert!(memo["outcome"].is_null(), "{store}");
    }
    assert_eq!(world.said("ships"), "", "{said}");
    assert!(world.event_kinds().is_empty(), "{:?}", world.event_kinds());
    assert_eq!(world.held_lines(), 0, "{said}");
}

#[test]
fn a_sigint_during_the_ship_s_origin_url_read_defers_the_ship() {
    a_signal_during_a_hung_ship_read_defers(ShipRead::OriginUrl, libc::SIGINT, 130);
}

#[test]
fn a_sigterm_during_the_ship_s_pull_request_view_defers_the_ship() {
    a_signal_during_a_hung_ship_read_defers(ShipRead::PullView, libc::SIGTERM, 143);
}

#[test]
fn a_sigint_during_the_ship_s_forgejo_read_defers_the_ship() {
    a_signal_during_a_hung_ship_read_defers(ShipRead::ForgejoPull, libc::SIGINT, 130);
}

impl World {
    /// A worktree of `prog/p/<id>` holding one commit origin has not seen.
    fn ticket_worktree(&self, id: &str) -> PathBuf {
        let path = self.root.join(format!("wt-{id}"));
        let branch = format!("prog/p/{id}");
        let at = path.to_str().expect("utf8");
        git(
            &self.repo(),
            &["worktree", "add", "-q", "-b", &branch, at, "main"],
        );
        std::fs::write(path.join("work.txt"), "work\n").expect("work");
        git(&path, &["add", "work.txt"]);
        git(&path, &["commit", "-q", "-m", "work"]);
        path
    }

    /// Launches the ready tickets and waits for their sessions to end.
    fn end_the_sessions(&self) {
        let output = self.drive(&[]);
        assert!(output.status.success(), "{}", text(&output.stderr));
        self.wait_for_results(3);
    }
}

#[test]
fn a_sigint_during_the_reap_s_fetch_defers_the_reap_and_ends_the_pass() {
    let world = World::new("sig-reap-fetch");
    let closed = ticket("closed", "", "Done") + "\n## Resolution\n\nDone.\n";
    std::fs::write(world.map_dir().join("t9.md"), closed).expect("ticket");
    git(&world.repo(), &["add", "-A"]);
    git(&world.repo(), &["commit", "-q", "-m", "closed"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    world.end_the_sessions();
    let ended = world.ticket_worktree("t2");
    git(&world.repo(), &["push", "-q", "origin", "prog/p/t2"]);
    let done = world.ticket_worktree("t9");
    let footprints = world.state.join("orchestrator/footprints.json");
    let _ = std::fs::remove_file(&footprints); // none yet: nothing to remove
    let dir = world.map_dir();
    let lock = dir.join("map.md");
    let mut held = world.held_on(
        &["drive", "p", "--dir", dir.to_str().expect("utf8")],
        "",
        Some(("fetch origin", lock.to_str().expect("utf8"))),
        &world.root.join("no-sweep.py"),
    );
    let said = cut_by(&mut held, libc::SIGINT, 130);
    assert!(
        said.contains("kept prog/p/t9: deferred to the next pass"),
        "{said}"
    );
    assert!(!said.contains("fetch failed"), "{said}");
    assert!(done.exists() && ended.exists(), "{said}");
    assert!(!footprints.exists(), "{said}");
}

/// A hand-run reap's one line about the signal that cut it.
const PARTIAL: &str =
    "greenlift: reap: interrupted; this report is partial, run the same command again";

/// A world whose ticket t9 is closed on origin.
fn closed_t9(tag: &str) -> World {
    let world = World::new(tag);
    let closed = ticket("closed", "", "Done") + "\n## Resolution\n\nDone.\n";
    std::fs::write(world.map_dir().join("t9.md"), closed).expect("ticket");
    git(&world.repo(), &["add", "-A"]);
    git(&world.repo(), &["commit", "-q", "-m", "closed"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    world
}

/// Which maps a hand-run reap is asked for.
#[derive(Clone, Copy)]
enum Maps {
    Named,
    Every,
}

/// `programme reap` run by hand, signalled while a `git` call matching `own`
/// hangs: it says once that the report is partial and no `git` is left
/// running.
fn a_hand_run_reap_cut(
    world: &World,
    maps: Maps,
    own: &str,
    signal: libc::c_int,
    code: i32,
) -> String {
    let dir = world.map_dir();
    let lock = dir.join("map.md");
    let root = world.root.to_str().expect("utf8");
    let named = ["reap", "p", "--dir", dir.to_str().expect("utf8")];
    let every = ["reap", "--all", "--root", root];
    let mut held = world.held_on(
        match maps {
            Maps::Named => &named,
            Maps::Every => &every,
        },
        "",
        Some((own, lock.to_str().expect("utf8"))),
        &world.root.join("no-sweep.py"),
    );
    let said = cut_by(&mut held, signal, code);
    assert_eq!(said.matches(PARTIAL).count(), 1, "{said}");
    assert!(!said.contains("fetch failed"), "{said}");
    said
}

#[test]
fn a_sigint_during_a_hand_run_reap_s_fetch_defers_it() {
    let world = closed_t9("sig-hand-reap");
    let done = world.ticket_worktree("t9");
    let said = a_hand_run_reap_cut(&world, Maps::Named, "fetch origin", libc::SIGINT, 130);
    assert!(
        said.contains("kept prog/p/t9: deferred to the next pass"),
        "{said}"
    );
    assert!(done.exists(), "{said}");
}

#[test]
fn a_sigterm_during_a_hand_run_reap_of_every_map_stops_at_the_first() {
    let world = closed_t9("sig-hand-reap-all");
    sibling_with_ticket(&world, "beta", "closed");
    let done = world.ticket_worktree("t9");
    let said = a_hand_run_reap_cut(&world, Maps::Every, "fetch origin", libc::SIGTERM, 143);
    assert!(
        said.contains("kept prog/p/t9: deferred to the next pass"),
        "{said}"
    );
    assert!(!said.contains("beta"), "{said}");
    assert!(done.exists(), "{said}");
}

#[test]
fn a_sigint_while_a_hand_run_reap_lists_the_maps_is_no_failure() {
    let world = closed_t9("sig-hand-reap-list");
    sibling_with_ticket(&world, "beta", "closed");
    // The first `git` call of all.
    let said = a_hand_run_reap_cut(&world, Maps::Every, "*", libc::SIGINT, 130);
    // The read the signal ended is not reported: the partial line is all.
    assert!(!said.contains("git stopped in"), "{said}");
    assert!(!said.contains("greenlift: reap p"), "{said}");
    assert!(!said.contains("beta"), "{said}");
}

/// A stderr whose reader has gone: every write to it fails with `EPIPE`.
fn closed_pipe() -> Stdio {
    let (reader, writer) = std::io::pipe().expect("pipe");
    drop(reader);
    writer.into()
}

/// [`closed_t9`] with t1 edited long ago and origin ahead, so that a reap of
/// `p` notes the local work it set aside before it reads or fetches anything.
fn closed_t9_set_aside(tag: &str) -> World {
    let world = closed_t9(tag);
    let repo = world.repo();
    let ahead = ticket("open", "", "Five, on origin only");
    std::fs::write(world.map_dir().join("t5.md"), ahead).expect("ticket");
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "t5"]);
    git(&repo, &["push", "-q", "origin", "main"]);
    git(&repo, &["reset", "-q", "--hard", "HEAD~1"]);
    let edited = world.map_dir().join("t1.md");
    std::fs::write(&edited, ticket("open", "", "One, edited")).expect("edit");
    let long_ago = std::time::UNIX_EPOCH + Duration::from_secs(946_684_800);
    std::fs::File::options()
        .write(true)
        .open(&edited)
        .and_then(|file| file.set_modified(long_ago))
        .expect("mtime");
    world
}

/// The reader of a hand-run reap's stderr goes away (`2>&1 | head`): a note
/// is lost, and the signal still decides the exit status.
fn a_signalled_reap_with_a_closed_stderr_exits(signal: libc::c_int, code: i32) {
    let world = closed_t9_set_aside(&format!("reap-epipe-{signal}"));
    world.ticket_worktree("t9");
    let dir = world.map_dir();
    let lock = dir.join("map.md");
    let mut command = world.hanging(
        &["reap", "p", "--dir", dir.to_str().expect("utf8")],
        "",
        Some(("fetch origin", lock.to_str().expect("utf8"))),
        &world.root.join("no-sweep.py"),
        &[],
    );
    command.stderr(closed_pipe());
    let mut held = world.await_hang(command, "fetch origin");
    let said = cut_by(&mut held, signal, code);
    assert!(
        said.contains("kept prog/p/t9: deferred to the next pass"),
        "{said}"
    );
}

#[test]
fn a_sigint_to_a_hand_run_reap_with_a_closed_stderr_exits_130() {
    a_signalled_reap_with_a_closed_stderr_exits(libc::SIGINT, 130);
}

#[test]
fn a_sigterm_to_a_hand_run_reap_with_a_closed_stderr_exits_143() {
    a_signalled_reap_with_a_closed_stderr_exits(libc::SIGTERM, 143);
}

/// Unsignalled, a closed stderr changes neither the status nor the report:
/// a note on the way, a map that does not load, and a usage error.
#[test]
fn a_hand_run_reap_with_a_closed_stderr_exits_as_with_it_open() {
    let world = closed_t9_set_aside("reap-epipe");
    world.ticket_worktree("t9");
    let dir = world.map_dir();
    let dir = dir.to_str().expect("utf8");
    let missing = world.repo().join("docs/programmes/nope");
    let missing = missing.to_str().expect("utf8");
    let cases = [
        (["reap", "p", "--dir", dir], "1", 0, "local work older than"),
        (["reap", "nope", "--dir", missing], "1", 1, "reap nope: "),
        (
            ["reap", "p", "--dir", dir],
            "plenty",
            2,
            "GREENLIFT_DISK_FLOOR_GIB",
        ),
    ];
    for (args, floor, code, line) in cases {
        let command = || {
            let mut command = world.command(&args);
            command
                .env("HOME", &world.root)
                .env("GREENLIFT_DISK_FLOOR_GIB", floor);
            command
        };
        // The first run may remove the worktree: compare the ones after it.
        command().output().expect("greenlift runs");
        let open = command().output().expect("greenlift runs");
        let stderr = text(&open.stderr);
        assert_eq!(open.status.code(), Some(code), "{stderr}");
        assert!(stderr.contains(line), "{stderr}");
        let closed = command()
            .stderr(closed_pipe())
            .output()
            .expect("greenlift runs");
        assert_eq!(closed.status.code(), Some(code), "{args:?}");
        assert_eq!(text(&closed.stdout), text(&open.stdout), "{args:?}");
    }
}

/// The tick's reclaim step says its notes on stderr: with the reader gone the
/// tick exits as with it open. The stubs keep a real reclaim off this machine:
/// `find` fails, so no temp entry can pass for idle, and `pgrep` reports every
/// tool as running, so no cleaner is run.
#[test]
fn a_tick_that_notes_a_reclaim_exits_the_same_with_a_closed_stderr() {
    let world = World::new("reclaim-epipe");
    world.script("find", "exit 1\n");
    world.script("pgrep", "exit 0\n");
    world.script("lsof", "exit 1\n");
    world.script("greenbelay", "exit 1\n");
    let dir = world.state.join("orchestrator");
    std::fs::create_dir_all(&dir).expect("state");
    // Stopped: nothing is launched, swept or posted.
    std::fs::write(dir.join("stop.json"), "stop").expect("stop");
    let root = world.root.to_str().expect("utf8");
    let command = || {
        // `--quiet`: notify's own line is not one of the reclaim step's.
        let mut command = world.command(&["tick", "--root", root, "--quiet"]);
        command
            // A home that is not there: the temp source cannot be listed,
            // which is a note of the report.
            .env("HOME", world.root.join("no-home"))
            .env("GREENLIFT_SWEEP_SCRIPT", world.root.join("no-sweep.py"))
            .env("GREENLIFT_DISK_FLOOR_GIB", "1000000");
        command
    };
    // The first run does what only happens once: compare the ones after it.
    command().output().expect("greenlift runs");
    let open = command().output().expect("greenlift runs");
    let said = text(&open.stderr);
    assert!(said.contains("greenlift: reclaim: tmp: "), "{said}");
    let closed = command()
        .stderr(closed_pipe())
        .output()
        .expect("greenlift runs");
    assert_eq!(closed.status.code(), open.status.code(), "{said}");
}

/// The warnings of the `greenlift-programme` crate on the tick's path: with
/// the reader of stderr gone the tick exits and reports as with it open. The
/// stubs are those of the reclaim test above, for a host low on disk.
#[test]
fn a_tick_that_warns_from_the_programme_crate_exits_the_same_with_a_closed_stderr() {
    let world = World::new("programme-warn-epipe");
    world.script("find", "exit 1\n");
    world.script("pgrep", "exit 0\n");
    world.script("lsof", "exit 1\n");
    world.script("greenbelay", "exit 1\n");
    let dir = world.state.join("orchestrator");
    std::fs::create_dir_all(&dir).expect("state");
    std::fs::write(dir.join("stop.json"), "stop").expect("stop");
    // Directories where files go: the stamp cannot be written, and the
    // episode a free disk closes cannot be removed.
    std::fs::create_dir(dir.join("sweep.stamp")).expect("stamp");
    std::fs::create_dir(dir.join("disk-low.json")).expect("episode");
    let root = world.root.to_str().expect("utf8");
    let command = || {
        let mut command = world.command(&["tick", "--root", root, "--quiet"]);
        command
            .env("HOME", world.root.join("no-home"))
            .env("GREENLIFT_SWEEP_SCRIPT", world.root.join("no-sweep.py"))
            // The episode closes only with floor plus margin free: 2 GiB.
            .env("GREENLIFT_DISK_FLOOR_GIB", "1");
        command
    };
    // The first run does what only happens once: compare the ones after it.
    command().output().expect("greenlift runs");
    let open = command().output().expect("greenlift runs");
    let said = text(&open.stderr);
    for (warning, path) in [
        ("greenlift: could not write ", "/sweep.stamp: "),
        ("greenlift: could not remove ", "/disk-low.json: "),
    ] {
        let warned = |line: &str| line.starts_with(warning) && line.contains(path);
        assert!(said.lines().any(warned), "{said}");
    }
    let closed = command()
        .stderr(closed_pipe())
        .output()
        .expect("greenlift runs");
    assert_eq!(closed.status.code(), open.status.code(), "{said}");
    assert_eq!(text(&closed.stdout), text(&open.stdout), "{said}");
}

/// Removes `path`; one that is not there is removed already.
fn remove_if_there(path: &Path) {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            panic!("{}: {error}", path.display())
        }
        _ => {}
    }
}

/// The tick's budget, drive and notify lines are lost with a closed stderr,
/// and nothing else: the pass still runs and the exit status stays.
#[test]
fn a_tick_that_says_budget_drive_and_notify_lines_exits_the_same_with_a_closed_stderr() {
    let world = World::new("tick-epipe");
    // `p` loads and starts nothing: no ticket of it is due.
    for id in ["t1", "t2", "t3"] {
        let later = ticket("open", "", "Later").replace(
            "blocked_by = []\n",
            "blocked_by = []\ndue = \"2999-01-01\"\n",
        );
        std::fs::write(world.map_dir().join(format!("{id}.md")), later).expect("ticket");
    }
    git(&world.repo(), &["commit", "-q", "-am", "later"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    // `q` is approved and does not load.
    let broken = sibling_with_ticket(&world, "beta", "open");
    let dir = broken.join("docs/programmes/q");
    std::fs::write(dir.join("map.md"), MAP).expect("map");
    // Not UTF-8: the read of the map fails.
    std::fs::write(dir.join("b1.md"), [0xff]).expect("ticket");
    git(&broken, &["add", "-A"]);
    git(&broken, &["commit", "-q", "-m", "broken"]);
    git(&broken, &["push", "-q", "origin", "main"]);
    let root = world.root.to_str().expect("utf8");
    let budget = world.state.join("orchestrator/budget.json");
    let command = || {
        // The budget warning is said once a day.
        remove_if_there(&budget);
        let mut command = world.command(&["tick", "--root", root]);
        command
            .env("HOME", world.root.join("no-home"))
            .env("GREENLIFT_SWEEP_SCRIPT", world.root.join("no-sweep.py"))
            .env("GREENLIFT_ORCHESTRATOR_SPEND", "neither");
        command
    };
    let logged = || -> usize {
        std::fs::read_dir(world.state.join("drive"))
            .expect("drive")
            .flatten()
            .filter_map(|entry| std::fs::read_to_string(entry.path().join("pass.log")).ok())
            .map(|log| log.lines().count())
            .sum()
    };
    // The first run does what only happens once: compare the ones after it.
    command().output().expect("greenlift runs");
    let open = command().output().expect("greenlift runs");
    let said = text(&open.stderr);
    assert!(said.contains("GREENLIFT_ORCHESTRATOR_SPEND="), "{said}");
    assert!(said.contains("drive failed for: "), "{said}");
    assert!(said.contains("notify: "), "{said}");
    let before = logged();
    let closed = command()
        .stderr(closed_pipe())
        .output()
        .expect("greenlift runs");
    assert_eq!(closed.status.code(), open.status.code(), "{said}");
    assert_eq!(text(&closed.stdout), text(&open.stdout), "{said}");
    assert!(logged() > before, "{said}");
    // `2>&1 | head`: both streams on the closed pipe.
    let both = command()
        .stdout(closed_pipe())
        .stderr(closed_pipe())
        .status()
        .expect("greenlift runs");
    assert_eq!(both.code(), open.status.code(), "{said}");
}

/// The line about a `stranded.log` that cannot be rotated is lost with a
/// closed stderr, and the tick goes on.
#[test]
fn a_tick_that_cannot_rotate_the_stranded_log_exits_the_same_with_a_closed_stderr() {
    let world = World::new("rotate-epipe");
    let dir = world.state.join("orchestrator");
    // A directory where the older log goes: the rename fails.
    std::fs::create_dir_all(dir.join("stranded.log.1")).expect("state");
    // Over the rotation limit and not writable: no child is started.
    let log = dir.join("stranded.log");
    std::fs::write(&log, vec![b'x'; 300 * 1024]).expect("log");
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o400)).expect("mode");
    // Nothing is launched: the map is a proposal.
    let map = world.map_dir().join("map.md");
    std::fs::write(&map, MAP.replace("\"approved\"\n", "\"proposed\"\n")).expect("map");
    git(&world.repo(), &["commit", "-q", "-am", "proposed"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let root = world.root.to_str().expect("utf8");
    let command = || {
        // Due again, and no pass stands for one that still runs.
        remove_if_there(&dir.join("stranded.stamp"));
        remove_if_there(&dir.join("stranded.pid"));
        let mut command = world.command(&["tick", "--root", root, "--quiet"]);
        command
            .env("HOME", world.root.join("no-home"))
            .env("GREENLIFT_SWEEP_SCRIPT", world.root.join("no-sweep.py"));
        command
    };
    // The first run does what only happens once: compare the ones after it.
    command().output().expect("greenlift runs");
    let open = command().output().expect("greenlift runs");
    let said = text(&open.stderr);
    assert!(said.contains("could not rotate "), "{said}");
    let closed = command()
        .stderr(closed_pipe())
        .output()
        .expect("greenlift runs");
    assert_eq!(closed.status.code(), open.status.code(), "{said}");
    assert_eq!(text(&closed.stdout), text(&open.stdout), "{said}");
}

/// A hand-run `reap` of `world` held in `git worktree remove`, in a process
/// group of its own, and the worktree it is removing. The fake removes it
/// once `$FAKE_DIR/release` exists; unreleased, it fails after 180 s without
/// removing.
fn a_reap_held_in_removal(world: &World) -> (Held, PathBuf) {
    use std::os::unix::process::CommandExt;
    let done = world.root.join("wt-t9");
    let at = done.to_str().expect("utf8");
    git(
        &world.repo(),
        &["worktree", "add", "-q", "-b", "prog/p/t9", at, "main"],
    );
    world.script("lsof", "exit 1\n");
    let real = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .expect("git on PATH");
    world.script(
        "git",
        &format!(
            "case \"$*\" in\n'worktree remove'*)\n\
             \x20 echo $$ >> \"$FAKE_DIR/hung\"; : > \"$FAKE_DIR/removing\"\n\
             \x20 n=0\n\
             \x20 while [ ! -e \"$FAKE_DIR/release\" ]; do\n\
             \x20   [ $n -lt 1800 ] || exit 1; sleep 0.1; n=$((n+1))\n\
             \x20 done ;;\n\
             esac\nexec '{}' \"$@\"\n",
            real.display()
        ),
    );
    let file = |name: &str| std::fs::File::create(world.out.join(name)).expect("output");
    let dir = world.map_dir();
    let mut command = world.command(&["reap", "p", "--dir", dir.to_str().expect("utf8")]);
    command
        .env("HOME", &world.root)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(file("stdout"))
        .stderr(file("stderr"));
    // SAFETY: `signal` is async-signal-safe, and nothing else runs between
    // the fork and the exec.
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            Ok(())
        });
    }
    let mut held = Held {
        child: command.spawn().expect("greenlift runs"),
        out: world.out.clone(),
    };
    let removing = world.out.join("removing");
    held.wait_until("the removal under way", || removing.exists());
    (held, done)
}

/// A Ctrl-C reaches the whole process group: the removal under way has its
/// own, is finished, and the reap then exits as interrupted.
#[test]
fn a_group_sigint_during_a_hand_run_removal_finishes_it() {
    let world = closed_t9("sig-hand-reap-remove");
    let (mut held, done) = a_reap_held_in_removal(&world);
    let group = i32::try_from(held.child.id()).expect("pid");
    // SAFETY: `kill` takes plain integers; the group is the child's own.
    assert_eq!(unsafe { libc::kill(-group, libc::SIGINT) }, 0);
    // Said while the removal still waits.
    held.wait_for_the_acknowledgement();
    std::fs::write(world.out.join("release"), "").expect("release");
    let exit = held.exit_code(Duration::from_secs(20));
    let said = held.said();
    assert_eq!(exit, Some(130), "{said}");
    assert!(!done.exists(), "{said}");
    assert_eq!(said.matches(PARTIAL).count(), 1, "{said}");
}

/// The removal is a write, so no read is alive: a second Ctrl-C does what an
/// unhandled one does and kills the reap at once.
#[test]
fn a_second_sigint_with_no_git_read_alive_kills_the_reap() {
    use std::os::unix::process::ExitStatusExt;
    let world = closed_t9("sig-second-no-read");
    let (mut held, done) = a_reap_held_in_removal(&world);
    held.signal(libc::SIGINT);
    // Two pending signals of one number merge: the first is taken first.
    held.wait_for_the_acknowledgement();
    held.signal(libc::SIGINT);
    let status = held.ended(Duration::from_secs(10));
    let said = held.said();
    assert_eq!(status.signal(), Some(libc::SIGINT), "{status:?}: {said}");
    assert!(done.exists(), "{said}");
    assert!(!said.contains(PARTIAL), "{said}");
}

#[test]
fn a_sigint_during_the_lossless_reap_s_fetch_skips_the_pass_as_interrupted() {
    let world = World::new("sig-lossless");
    world.end_the_sessions();
    let kept = world.ticket_worktree("t2");
    let dir = world.map_dir();
    let lock = dir.join("map.md");
    let mut held = world.held_under(
        &["drive", "p", "--dir", dir.to_str().expect("utf8")],
        "",
        Some(("fetch --prune origin", lock.to_str().expect("utf8"))),
        &world.root.join("no-sweep.py"),
        &[("GREENLIFT_DISK_FLOOR_GIB", "1000000")],
    );
    let said = cut_by(&mut held, libc::SIGINT, 130);
    assert!(said.contains("deferred to the next pass"), "{said}");
    assert!(!said.contains("fetch failed"), "{said}");
    assert!(kept.exists(), "{said}");
    let log = world.pass_logs();
    assert!(log.contains("skipped: interrupted"), "{log}\n{said}");
    assert!(!log.contains("GiB free"), "{log}");
}

/// A second Ctrl-C inside the 1 s grace must not leave a `git` that ignores
/// SIGTERM running: the read kills its group at once.
#[test]
fn a_second_sigint_in_the_grace_kills_a_git_that_ignores_sigterm() {
    let world = World::new("sig-second");
    world.end_the_sessions();
    world.ticket_worktree("t2");
    let dir = world.map_dir();
    let lock = dir.join("map.md");
    let mut held = world.held_under(
        &["drive", "p", "--dir", dir.to_str().expect("utf8")],
        "",
        Some(("fetch --prune origin", lock.to_str().expect("utf8"))),
        &world.root.join("no-sweep.py"),
        &[
            ("GREENLIFT_DISK_FLOOR_GIB", "1000000"),
            ("FAKE_HANG_IGNORE_TERM", "1"),
        ],
    );
    let hung: Vec<i32> = std::fs::read_to_string(world.out.join("hung"))
        .expect("hung")
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect();
    assert!(!hung.is_empty());
    held.signal(libc::SIGINT);
    std::thread::sleep(Duration::from_millis(100));
    held.signal(libc::SIGINT);
    let second = Instant::now();
    let code = held.exit_code(Duration::from_secs(10));
    assert_eq!(code, Some(130), "{}", held.said());
    // At once: well inside the 1 s grace a first signal alone would wait out.
    assert!(
        second.elapsed() < Duration::from_millis(700),
        "{:?}",
        second.elapsed()
    );
    let alive = |pid: i32| {
        // SAFETY: signal 0 only probes for the process.
        unsafe { libc::kill(pid, 0) == 0 }
    };
    // The drive has exited: nothing it started may still run.
    let left: Vec<_> = hung.iter().filter(|pid| alive(**pid)).collect();
    assert!(left.is_empty(), "still running: {left:?}\n{}", held.said());
}

#[test]
fn a_sigint_during_the_proof_of_a_push_records_nothing() {
    let world = World::new("sig-push");
    world.end_the_sessions();
    world.ticket_worktree("t2");
    world.script("greengate", "exit 0\n");
    // No process works in any worktree.
    world.script("lsof", "exit 1\n");
    let dir = world.map_dir();
    let lock = dir.join("map.md");
    let mut held = world.held_on(
        &["drive", "p", "--dir", dir.to_str().expect("utf8")],
        "",
        Some((
            "ls-remote origin refs/heads/prog/p/t2",
            lock.to_str().expect("utf8"),
        )),
        &world.root.join("no-sweep.py"),
    );
    let said = cut_by(&mut held, libc::SIGINT, 130);
    assert!(
        said.contains("push of t2 not confirmed: interrupted; the next pass checks it"),
        "{said}"
    );
    assert!(
        !world.state.join("orchestrator/push-failed/p.t2").exists(),
        "{said}"
    );
    let events =
        std::fs::read_to_string(world.state.join("orchestrator/events.jsonl")).unwrap_or_default();
    assert!(!events.contains("push_failed"), "{events}");
    assert!(!events.contains("\"pushed\""), "{events}");
}

#[test]
fn every_line_of_a_multi_line_drive_message_is_headed() {
    let world = World::new("headed");
    let config = world.root.join("claude\nconfig");
    std::fs::create_dir_all(&config).expect("config dir");
    std::fs::write(config.join("settings.json"), "not json").expect("settings");
    let dir = world.map_dir();
    let out = world
        .command(&["drive", "p", "--dir", dir.to_str().expect("utf8")])
        .arg("--dry-run")
        .env("CLAUDE_CONFIG_DIR", &config)
        .output()
        .expect("greenlift runs");
    let stderr = text(&out.stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    let first = lines
        .iter()
        .position(|line| line.ends_with("/claude"))
        .unwrap_or_else(|| panic!("no settings message: {stderr}"));
    let message = &lines[first..first + 2];
    assert!(message[1].contains("config/settings.json: "), "{stderr}");
    for line in message {
        assert!(line.starts_with("greenlift: "), "{stderr}");
    }
}

/// The `.rs` files under `dir` that are not test files.
fn sources_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("source dir") {
        let path = entry.expect("source entry").path();
        let name = path.file_name().and_then(|name| name.to_str());
        if path.is_dir() {
            found.extend(sources_under(&path));
        } else if name.is_some_and(|name| {
            name.ends_with(".rs") && name != "tests.rs" && !name.ends_with("_tests.rs")
        }) {
            found.push(path);
        }
    }
    found
}

/// `source` without its trailing `#[cfg(test)] mod` block.
fn without_test_mod(source: &str) -> &str {
    let Some(start) = source.rfind("\n#[cfg(test)]\n") else {
        return source;
    };
    let block = &source[start..];
    let opens_mod = block
        .lines()
        .nth(2)
        .is_some_and(|line| line.contains("mod ") && line.ends_with('{'));
    let ends_file = block.trim_end().ends_with("\n}");
    if opens_mod && ends_file {
        &source[..start]
    } else {
        source
    }
}

#[test]
fn only_the_head_functions_spell_a_drive_head() {
    // The functions of `pass.rs` that spell a head, or read one to re-head it.
    const HEADS: [&str; 5] = [
        "fn drive_lines(",
        "fn drive_warning_lines(",
        "fn map_lines(",
        "fn map_warning_lines(",
        "fn headed_lines(",
    ];
    // Literals elsewhere that read a head rather than write one.
    const EXCEPTIONS: [(&str, &str); 1] = [("steps.rs", ".strip_prefix(\"greenlift: warning: \")")];
    let programme = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/cli/programme");
    let mut files = vec![programme.join("drive.rs")];
    files.extend(sources_under(&programme.join("drive")));
    let mut unrouted = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("source");
        let mut in_head = false;
        for (number, line) in without_test_mod(&source).lines().enumerate() {
            if file.ends_with("drive/pass.rs") && HEADS.iter().any(|head| line.contains(head)) {
                in_head = true;
            }
            let excepted = EXCEPTIONS
                .iter()
                .any(|(name, code)| file.ends_with(name) && line.contains(code));
            let spells = line.contains("\"greenlift: ") || line.contains("\"\\ngreenlift: ");
            if spells && !in_head && !excepted {
                unrouted.push(format!("{}:{}: {line}", file.display(), number + 1));
            }
            if line == "}" {
                in_head = false;
            }
        }
    }
    assert!(unrouted.is_empty(), "{unrouted:#?}");
}

/// A world whose ticks start nothing (the map is a proposal), and the tick
/// run in it, with no webhook file and `spend` as the spend variable.
fn quiet_tick(tag: &str) -> (World, impl Fn(&World, &str) -> Command) {
    let world = World::new(tag);
    let map = world.map_dir().join("map.md");
    std::fs::write(&map, MAP.replace("\"approved\"\n", "\"proposed\"\n")).expect("map");
    git(&world.repo(), &["commit", "-q", "-am", "proposed"]);
    git(&world.repo(), &["push", "-q", "origin", "main"]);
    let tick = |world: &World, spend: &str| {
        let root = world.root.to_str().expect("utf8");
        let mut command = world.command(&["tick", "--root", root]);
        command
            .env("HOME", world.root.join("no-home"))
            .env("GREENLIFT_SWEEP_SCRIPT", world.root.join("no-sweep.py"))
            .env("GREENLIFT_ORCHESTRATOR_SPEND", spend);
        command
    };
    (world, tick)
}

const BUDGET_WARNING: &str = "GREENLIFT_ORCHESTRATOR_SPEND=";
const NO_WEBHOOK: &str = "notify: no webhook file at ";

#[test]
fn a_once_only_tick_line_lost_to_a_gone_reader_is_said_by_the_next_tick() {
    let (world, tick) = quiet_tick("once-epipe");
    let unheard = tick(&world, "neither")
        .stderr(closed_pipe())
        .output()
        .expect("greenlift runs");
    // A tick that ended early would never have reached the line.
    assert!(unheard.status.success(), "{:?}", unheard.status);
    let next = tick(&world, "neither").output().expect("greenlift runs");
    let said = text(&next.stderr);
    assert!(said.contains(BUDGET_WARNING), "{said}");
    assert!(said.contains(NO_WEBHOOK), "{said}");
    let after = tick(&world, "neither").output().expect("greenlift runs");
    let said = text(&after.stderr);
    assert!(!said.contains(BUDGET_WARNING), "{said}");
    assert!(!said.contains(NO_WEBHOOK), "{said}");
}

#[test]
fn a_tick_with_no_budget_warning_leaves_a_later_one_of_the_day_to_be_said() {
    let (world, tick) = quiet_tick("once-none");
    let first = tick(&world, "notional").output().expect("greenlift runs");
    let said = text(&first.stderr);
    assert!(!said.contains(BUDGET_WARNING), "{said}");
    let next = tick(&world, "neither").output().expect("greenlift runs");
    let said = text(&next.stderr);
    assert!(said.contains(BUDGET_WARNING), "{said}");
}
