//! A driver clears with three ticket sessions running, and the next driver
//! adopts them (drive-only t11): `greenlift programme launches` lists the
//! three from their launch records, no ticket is claimed twice, `greenlift
//! programme wait` reports a session the new driver did not launch, and
//! the fourth ticket starts once a slot frees. Through the real binary on
//! a fixture repository, with a fake launcher (`GREENLIFT_LAUNCHER`) that
//! holds each session until its ticket's gate file exists.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};
use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "# Demo\n\n## Destination\n\nShip it.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\nNone.\n\n## Not yet specified\n\nNone.\n\n## Out of scope\n\nNone.\n";

const DRIVER_A: &str = "sess-driver-a";
const DRIVER_B: &str = "sess-driver-b";

/// The fake: `-n p/t1` names its gate, `<FAKE_DIR>/p_t1.go`. It writes
/// `p_t1.started`, waits for the gate (at most 60 s), prints a result
/// whose session is its `--session-id` and exits 0; with `p_t1.linger`, it
/// sleeps 3 s between the result and the exit, as a real session's
/// SessionEnd hooks do.
const FAKE: &str = r#"#!/bin/sh
sid=""; name=""; prev=""
for a in "$@"; do
  if [ "$prev" = "--session-id" ]; then sid="$a"; fi
  if [ "$prev" = "-n" ]; then name="$a"; fi
  prev="$a"
done
tag=$(printf '%s' "$name" | tr '/' '_')
: > "$FAKE_DIR/$tag.started"
i=0
while [ ! -e "$FAKE_DIR/$tag.go" ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done
printf '{"type":"result","is_error":false,"session_id":"%s","result":"worked\\nDONE https://example.com/pull/%s"}\n' "$sid" "$tag"
if [ -e "$FAKE_DIR/$tag.linger" ]; then sleep 3; fi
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

fn ticket(status: &str, name: &str) -> String {
    format!(
        "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"{status}\"\nblocked_by = []\n+++\n# {name}\n\n## Question\n\nWhich?\n"
    )
}

struct World {
    _scratch: TempDir,
    root: PathBuf,
    state: PathBuf,
    fake: PathBuf,
    out: PathBuf,
}

impl World {
    fn new(tag: &str) -> Self {
        let scratch = short_temp_dir(&format!("clear-{tag}"));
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
        for (id, name) in [
            ("t1", "One"),
            ("t2", "Two"),
            ("t3", "Three"),
            ("t4", "Four"),
        ] {
            std::fs::write(dir.join(format!("{id}.md")), ticket("open", name)).expect("ticket");
        }
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let out = root.join("fake-out");
        std::fs::create_dir_all(&out).expect("fake out");
        let fake = root.join("fake-claude");
        std::fs::write(&fake, FAKE).expect("fake");
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        Self {
            _scratch: scratch,
            root,
            state,
            fake,
            out,
        }
    }

    fn repo(&self) -> String {
        self.root.join("alpha").to_str().expect("utf8").to_string()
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
        command
            .env("GREENLIFT_CONFIG_DIR", self.root.join("config"))
            .env("GREENGATE_HOST_SLOTS", "4")
            .env("GREENHARNESS_SLOT_DIR", self.root.join("slots"))
            .env("GREENLIFT_STATE_DIR", &self.state)
            .env("GREENLIFT_LAUNCHER", &self.fake)
            .env("FAKE_DIR", &self.out)
            .arg("programme")
            .args(args);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("greenlift runs")
    }

    fn claim(&self, id: &str, session: &str) -> Option<i32> {
        let repo = self.repo();
        self.run(&["claim", "p", id, "--dir", &repo, "--session", session])
            .status
            .code()
    }

    fn spawn_launch(&self, id: &str, driver: &str) -> Child {
        let repo = self.repo();
        self.command(&[
            "launch", "p", id, "--dir", &repo, "--driver", driver, "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launch")
    }

    fn launches(&self, driver: &str, extra: &[&str]) -> Output {
        let repo = self.repo();
        let mut args = vec![
            "launches",
            "p",
            "--dir",
            &repo,
            "--no-fetch",
            "--driver",
            driver,
        ];
        args.extend_from_slice(extra);
        self.run(&args)
    }

    fn launches_json(&self, driver: &str) -> Vec<Value> {
        let out = self.launches(driver, &["--json"]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        serde_json::from_slice::<Value>(&out.stdout)
            .expect("launches json")
            .as_array()
            .expect("array")
            .clone()
    }

    fn open_gate(&self, id: &str) {
        std::fs::write(self.out.join(format!("p_{id}.go")), "").expect("gate");
    }

    /// Waits until the session of every `(ticket, launcher)` has started and
    /// its pid is recorded. A launcher that exits before its session started
    /// fails the test at once, and so does the deadline; both stop the
    /// launchers and print their stderr.
    fn wait_for_starts(&self, deadline: Instant, launchers: &mut [(&str, Child)]) {
        let started = |id: &str| self.out.join(format!("p_{id}.started")).exists();
        loop {
            let mut waiting = false;
            let mut failed = None;
            for (id, launcher) in launchers.iter_mut() {
                if started(id) {
                    continue;
                }
                waiting = true;
                let status = launcher.try_wait().expect("launcher status");
                // It may have started between the two looks.
                if let Some(status) = status.filter(|_| !started(id)) {
                    failed = Some(format!(
                        "the launcher of {id} exited before its session started: {status}"
                    ));
                }
            }
            // The launcher records the session's pid just after the spawn: a
            // test that kills it sooner leaves a session nothing can follow.
            if !waiting && self.pids_recorded(launchers) {
                return;
            }
            if failed.is_none() && Instant::now() >= deadline {
                failed = Some("timed out waiting for the sessions and their pids".to_string());
            }
            if let Some(why) = failed {
                let said: Vec<String> = launchers
                    .iter_mut()
                    .map(|(id, launcher)| format!("{id}: {}", stop(launcher)))
                    .collect();
                panic!("{why}\n{}", said.join("\n"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn pids_recorded(&self, launchers: &[(&str, Child)]) -> bool {
        let rows = self.launches_json(DRIVER_A);
        launchers
            .iter()
            .all(|(id, _)| row(&rows, id)["pid"].is_u64())
    }

    fn wait_for(&self, what: &str, deadline: Instant, ready: impl Fn() -> bool) {
        while !ready() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Stops `launcher` and its descendants when it still runs: its exit status
/// and stderr.
fn stop(launcher: &mut Child) -> String {
    use std::io::Read;
    if launcher.try_wait().expect("launcher status").is_none() {
        kill_tree(launcher.id());
    }
    let status = launcher.wait().expect("reaped");
    let mut said = String::new();
    if let Some(mut stderr) = launcher.stderr.take() {
        stderr.read_to_string(&mut said).expect("stderr");
    }
    format!("{status}\n{said}")
}

fn row<'a>(rows: &'a [Value], ticket: &str) -> &'a Value {
    rows.iter()
        .find(|row| row["ticket"] == ticket)
        .unwrap_or_else(|| panic!("no row for {ticket}: {rows:?}"))
}

#[test]
fn a_driver_clears_with_three_running_and_the_next_one_adopts_them() {
    let world = World::new("adopt");
    let deadline = Instant::now() + Duration::from_secs(60);

    // Driver A claims and launches t1 to t3; each session waits at its gate.
    let mut launchers = Vec::new();
    for id in ["t1", "t2", "t3"] {
        assert_eq!(world.claim(id, DRIVER_A), Some(0), "driver A claims {id}");
        launchers.push((id, world.spawn_launch(id, DRIVER_A)));
    }
    world.wait_for_starts(deadline, &mut launchers);
    // The clear: driver A's launch calls are stopped as Claude Code's
    // TaskStop stops a background call, the launcher and every descendant
    // it still has. The sessions are detached from that tree and go on.
    for (_, mut launcher) in launchers {
        kill_tree(launcher.id());
        launcher.wait().expect("reaped");
    }

    // Driver B lists the three as running, each under its own session.
    let rows = world.launches_json(DRIVER_B);
    assert_eq!(rows.len(), 3, "{rows:?}");
    for id in ["t1", "t2", "t3"] {
        let listed = row(&rows, id);
        assert_eq!(listed["state"], "running", "{listed}");
        assert_eq!(listed["driver"], DRIVER_A);
        assert_eq!(listed["claim_held"], true);
        assert!(listed["pid"].as_u64().is_some(), "{listed}");
    }
    // It claims none of them twice.
    for id in ["t1", "t2", "t3"] {
        assert_eq!(world.claim(id, DRIVER_B), Some(3), "{id} is held");
    }

    // It waits on t1, which it did not launch; t1 ends and reports.
    let repo = world.repo();
    let waiter = world
        .command(&["wait", "p", "t1", "--dir", &repo, "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("wait");
    world.open_gate("t1");
    let waited = waiter.wait_with_output().expect("wait ends");
    assert_eq!(waited.status.code(), Some(0), "{}", text(&waited.stderr));
    let end: Value = serde_json::from_slice(&waited.stdout).expect("wait json");
    assert_eq!(end["verb"], "greenlift programme wait");
    assert_eq!(end["state"], "ok");
    assert_eq!(end["exit"], 0);
    assert_eq!(end["detail"]["ticket"], "t1");
    assert_eq!(end["detail"]["report"]["kind"], "done");
    assert_eq!(
        end["detail"]["report"]["text"],
        "DONE https://example.com/pull/p_t1"
    );
    assert_eq!(
        end["detail"]["session_exit"], 0,
        "the detaching shell wrote the exit status"
    );

    // A slot is free: the fourth ticket is claimed and launched.
    assert_eq!(world.claim("t4", DRIVER_B), Some(0));
    world.open_gate("t4");
    let fourth = world
        .spawn_launch("t4", DRIVER_B)
        .wait_with_output()
        .expect("launch t4");
    assert_eq!(fourth.status.code(), Some(0), "{}", text(&fourth.stderr));
    // Still nothing claimed twice.
    assert_eq!(world.claim("t2", DRIVER_B), Some(3));

    let rows = world.launches_json(DRIVER_B);
    assert_eq!(row(&rows, "t1")["state"], "done");
    assert_eq!(row(&rows, "t4")["state"], "done");
    assert_eq!(row(&rows, "t2")["state"], "running");

    // Let t2 and t3 finish so nothing outlives the test.
    world.open_gate("t2");
    world.open_gate("t3");
    world.wait_for("t2 and t3 to report", deadline, || {
        let rows = world.launches_json(DRIVER_B);
        ["t2", "t3"]
            .iter()
            .all(|id| row(&rows, id)["state"] == "done")
    });
}

/// The session prints its result, then exits 3 s later, and only then does
/// the detaching shell write its status: `wait` reports the status, not
/// `null` (follow-ups f71).
#[test]
fn wait_reports_the_exit_status_of_a_session_that_lingers_after_its_result() {
    let world = World::new("linger");
    let deadline = Instant::now() + Duration::from_secs(60);
    assert_eq!(world.claim("t1", DRIVER_A), Some(0));
    std::fs::write(world.out.join("p_t1.linger"), "").expect("linger");
    let mut launchers = [("t1", world.spawn_launch("t1", DRIVER_A))];
    world.wait_for_starts(deadline, &mut launchers);
    let [(_, mut launcher)] = launchers;
    kill_tree(launcher.id());
    launcher.wait().expect("reaped");

    let repo = world.repo();
    let waiter = world
        .command(&["wait", "p", "t1", "--dir", &repo, "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("wait");
    world.open_gate("t1");
    let waited = waiter.wait_with_output().expect("wait ends");
    let stderr = text(&waited.stderr);
    assert_eq!(waited.status.code(), Some(0), "{stderr}");
    let end: Value = serde_json::from_slice(&waited.stdout).expect("wait json");
    assert_eq!(end["detail"]["report"]["kind"], "done", "{end}");
    assert_eq!(
        end["detail"]["session_exit"], 0,
        "the status written after the result: {stderr}"
    );
    assert_eq!(
        stderr
            .matches("ended; waiting up to 30 s for its exit status")
            .count(),
        1,
        "{stderr}"
    );
    assert!(!stderr.contains("its report is unchecked"), "{stderr}");
}

#[test]
fn prune_drops_closed_tickets_and_keeps_an_open_report() {
    let world = World::new("prune");
    for id in ["t1", "t2"] {
        assert_eq!(world.claim(id, DRIVER_A), Some(0));
        world.open_gate(id);
        let out = world
            .spawn_launch(id, DRIVER_A)
            .wait_with_output()
            .expect("launch");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    }
    // t1 closes on the map; t2 stays open with its report unfolded.
    let dir = world.root.join("alpha/docs/programmes/p");
    std::fs::write(dir.join("t1.md"), ticket("closed", "One")).expect("close t1");
    git(
        &world.root.join("alpha"),
        &["commit", "-q", "-am", "close t1"],
    );
    let out = world.launches(DRIVER_B, &["--prune"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let listed = text(&out.stdout);
    assert!(listed.contains("t1\t"), "listed before pruning: {listed}");
    assert!(
        text(&out.stderr).contains("pruned 1 launches: t1"),
        "{}",
        text(&out.stderr)
    );
    let rows = world.launches_json(DRIVER_B);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(row(&rows, "t2")["state"], "done");
    let left: Vec<_> = std::fs::read_dir(world.state.join("launches"))
        .expect("launches dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        left.len(),
        4,
        "t2's record, result, stderr and exit: {left:?}"
    );
}

#[test]
fn a_session_gone_with_its_claim_is_ended_and_wait_releases_it() {
    let world = World::new("gone");
    assert_eq!(world.claim("t1", DRIVER_A), Some(0));
    let mut launchers = [("t1", world.spawn_launch("t1", DRIVER_A))];
    let deadline = Instant::now() + Duration::from_secs(30);
    world.wait_for_starts(deadline, &mut launchers);
    let [(_, mut launcher)] = launchers;
    let rows = world.launches_json(DRIVER_B);
    let pid = row(&rows, "t1")["pid"].as_u64().expect("pid") as i32;
    // Launcher and session both die: no result, no SessionEnd.
    launcher.kill().expect("kill the launcher");
    launcher.wait().expect("reaped");
    kill_hard(pid);
    world.wait_for("the session to die", deadline, || {
        row(&world.launches_json(DRIVER_B), "t1")["state"] == "ended"
    });
    let listed = row(&world.launches_json(DRIVER_B), "t1").clone();
    assert_eq!(
        listed["reason"], "gone with no result; its claim is still held",
        "{listed}"
    );
    let repo = world.repo();
    let out = world.run(&["wait", "p", "t1", "--dir", &repo]);
    assert_eq!(out.status.code(), Some(11), "{}", text(&out.stderr));
    assert!(
        !text(&out.stderr).contains("rerun:"),
        "{}",
        text(&out.stderr)
    );
    assert!(
        text(&out.stderr).contains("released leftover claim"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(world.claim("t1", DRIVER_B), Some(0), "the claim was freed");
}

#[test]
fn wait_on_a_ticket_with_no_launch_exits_3_and_says_what_to_run() {
    let world = World::new("none");
    let repo = world.repo();
    let out = world.run(&["wait", "p", "t3", "--dir", &repo]);
    assert_eq!(out.status.code(), Some(3));
    assert!(!text(&out.stderr).contains("rerun:"));
    assert!(
        text(&out.stderr)
            .contains("no launch record for t3 in p; run: greenlift programme launches p"),
        "{}",
        text(&out.stderr)
    );
    let empty = world.launches(DRIVER_B, &[]);
    assert_eq!(empty.status.code(), Some(0));
    assert!(empty.stdout.is_empty());
    assert!(text(&empty.stderr).contains("no launches for p"));
}

#[test]
fn a_live_claim_with_no_record_is_unrecorded_unless_it_is_the_callers() {
    let world = World::new("unrecorded");
    assert_eq!(world.claim("t2", DRIVER_A), Some(0));
    let rows = world.launches_json(DRIVER_B);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(row(&rows, "t2")["state"], "unrecorded");
    assert_eq!(row(&rows, "t2")["session"], DRIVER_A);
    assert!(
        world.launches_json(DRIVER_A).is_empty(),
        "the caller's own claim"
    );
}

/// SIGKILL to `pid` and every process below it, children first found.
fn kill_tree(pid: u32) {
    let out = Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .output()
        .expect("pgrep runs");
    for child in String::from_utf8_lossy(&out.stdout).split_whitespace() {
        kill_tree(child.parse().expect("a pid"));
    }
    let _ = Command::new("kill") // the process may already be gone
        .args(["-KILL", &pid.to_string()])
        .status();
}

fn kill_hard(pid: i32) {
    let status = Command::new("kill")
        .args(["-KILL", &pid.to_string()])
        .status()
        .expect("kill runs");
    assert!(status.success());
}

/// A fake that prints no result and exits at once: an ended launch with no
/// report.
const SILENT: &str = "#!/bin/sh\nexit 0\n";

fn use_fake(world: &World, script: &str) {
    std::fs::write(&world.fake, script).expect("fake");
}

#[test]
fn an_ended_launch_is_pruned_after_7_days_and_listed_in_text_first() {
    let world = World::new("old");
    use_fake(&world, SILENT);
    assert_eq!(world.claim("t2", DRIVER_A), Some(0));
    let out = world
        .spawn_launch("t2", DRIVER_A)
        .wait_with_output()
        .expect("launch");
    assert_eq!(out.status.code(), Some(4), "{}", text(&out.stderr));
    let listed = world.launches(DRIVER_B, &[]);
    let line = text(&listed.stdout);
    let fields: Vec<&str> = line.trim_end().split('\t').collect();
    assert_eq!(fields.len(), 4, "{line}");
    assert_eq!((fields[0], fields[2]), ("t2", "ended"), "{line}");
    assert_eq!(fields[3], "gone with no result", "{line}");
    // Younger than 7 days: kept although its ticket is open and it ended.
    let kept = world.launches(DRIVER_B, &["--prune"]);
    assert!(
        text(&kept.stderr).contains("pruned 0 launches"),
        "{}",
        text(&kept.stderr)
    );
    let launches = world.state.join("launches");
    let old = std::time::SystemTime::now() - Duration::from_secs(8 * 24 * 60 * 60);
    for entry in std::fs::read_dir(&launches).expect("launches") {
        let file = std::fs::File::options()
            .write(true)
            .open(entry.expect("entry").path())
            .expect("open");
        file.set_modified(old).expect("age the file");
    }
    let pruned = world.launches(DRIVER_B, &["--prune"]);
    assert!(
        text(&pruned.stderr).contains("pruned 1 launches: t2"),
        "{}",
        text(&pruned.stderr)
    );
    assert_eq!(std::fs::read_dir(&launches).expect("launches").count(), 0);
}

#[test]
fn a_record_that_cannot_be_written_is_a_warning_and_unreadable_launches_exit_1() {
    let world = World::new("unwritable");
    let launches = world.state.join("launches");
    std::fs::write(&launches, "not a directory").expect("block the directory");
    assert_eq!(world.claim("t2", DRIVER_A), Some(0));
    let out = world
        .spawn_launch("t2", DRIVER_A)
        .wait_with_output()
        .expect("launch");
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("`greenlift programme launches` may not list session"),
        "{stderr}"
    );
    // The result file cannot be created either, so nothing ran.
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    let repo = world.repo();
    let waited = world.run(&["wait", "p", "t2", "--dir", &repo]);
    assert_eq!(waited.status.code(), Some(1), "{}", text(&waited.stderr));
}

/// A session that still runs: its launcher is killed as a clear does, so
/// `wait` follows it by its pid. Returns the session's pid.
fn running_session(world: &World, id: &str) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(60);
    assert_eq!(world.claim(id, DRIVER_A), Some(0));
    let mut launchers = [(id, world.spawn_launch(id, DRIVER_A))];
    world.wait_for_starts(deadline, &mut launchers);
    let [(_, mut launcher)] = launchers;
    let pid = row(&world.launches_json(DRIVER_A), id)["pid"]
        .as_u64()
        .expect("pid") as u32;
    kill_tree(launcher.id());
    launcher.wait().expect("reaped");
    pid
}

/// A spawned `wait` whose stderr is collected as it arrives, so a test can
/// act on what the verb has printed instead of sleeping.
struct Watched {
    child: Child,
    seen: std::sync::Arc<std::sync::Mutex<String>>,
    reader: std::thread::JoinHandle<()>,
}

impl Watched {
    fn spawn(world: &World, args: &[&str]) -> Self {
        use std::io::Read;
        let mut child = world
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("wait");
        let mut stderr = child.stderr.take().expect("stderr");
        let seen = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let sink = std::sync::Arc::clone(&seen);
        let reader = std::thread::spawn(move || {
            let mut chunk = [0u8; 256];
            while let Ok(count) = stderr.read(&mut chunk) {
                if count == 0 {
                    break;
                }
                sink.lock()
                    .expect("lock")
                    .push_str(&String::from_utf8_lossy(&chunk[..count]));
            }
        });
        Watched {
            child,
            seen,
            reader,
        }
    }

    fn await_stderr(&self, world: &World, needle: &str) {
        let deadline = Instant::now() + Duration::from_secs(30);
        world.wait_for(needle, deadline, || {
            self.seen.lock().expect("lock").contains(needle)
        });
    }

    fn signal(&self, name: &str) {
        let sent = Command::new("kill")
            .args([&format!("-{name}"), &self.child.id().to_string()])
            .status()
            .expect("kill");
        assert!(sent.success());
    }

    /// The exit code, stdout and the whole of stderr.
    fn finish(self) -> (Option<i32>, Vec<u8>, String) {
        let out = self.child.wait_with_output().expect("wait ends");
        self.reader.join().expect("reader");
        let stderr = self.seen.lock().expect("lock").clone();
        (out.status.code(), out.stdout, stderr)
    }
}

fn last_line(bytes: &[u8]) -> String {
    text(bytes).lines().last().unwrap_or_default().to_string()
}

#[test]
fn wait_at_its_cap_exits_75_with_the_rerun_line_last_and_the_contract_json() {
    let world = World::new("cap");
    running_session(&world, "t1");
    let repo = world.repo();
    let started = Instant::now();
    let out = world.run(&["wait", "p", "t1", "--dir", &repo, "--wait", "1", "--json"]);
    assert!(
        started.elapsed() < Duration::from_millis(2500),
        "the cap holds"
    );
    assert_eq!(out.status.code(), Some(75), "{}", text(&out.stderr));
    let rerun = format!("rerun: greenlift programme wait p t1 --dir {repo} --wait 1");
    assert_eq!(last_line(&out.stderr), rerun);
    let end: Value = serde_json::from_slice(&out.stdout).expect("one json object");
    assert_eq!(end["state"], "pending");
    assert_eq!(end["exit"], 75);
    assert_eq!(end["cap_s"], 1);
    assert!(end["polls"].as_u64().unwrap_or(0) >= 1, "{end}");
    assert!(end["elapsed_s"].is_u64(), "{end}");
    assert_eq!(end["rerun"], rerun.trim_start_matches("rerun: "));
    assert_eq!(end["target"], "p/t1");
    // `--wait 0` reads once and ends the same way; the default cap is not
    // in the rerun line.
    let once = world.run(&["wait", "p", "t1", "--dir", &repo, "--wait", "0"]);
    assert_eq!(once.status.code(), Some(75));
    world.open_gate("t1");
    let done = world.run(&["wait", "p", "t1", "--dir", &repo]);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done.stderr));
    assert!(!text(&done.stderr).contains("rerun:"));
}

#[test]
fn wait_refuses_a_cap_above_570_with_exit_2() {
    let world = World::new("cap-max");
    let repo = world.repo();
    let out = world.run(&["wait", "p", "t1", "--dir", &repo, "--wait", "571"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("--wait"),
        "{}",
        text(&out.stderr)
    );
}

#[cfg(unix)]
#[test]
fn a_signal_stops_the_waiting_only_and_prints_the_rerun_line() {
    for (signal, code) in [("INT", 130), ("TERM", 143)] {
        let world = World::new(&format!("signal-{signal}"));
        let pid = running_session(&world, "t1");
        let repo = world.repo();
        let waiter = Watched::spawn(&world, &["wait", "p", "t1", "--dir", &repo, "--json"]);
        waiter.await_stderr(&world, "greenlift: waiting for t1");
        waiter.signal(signal);
        let started = Instant::now();
        let (status, stdout, stderr) = waiter.finish();
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(status, Some(code), "{stderr}");
        assert_eq!(
            last_line(stderr.as_bytes()),
            format!("rerun: greenlift programme wait p t1 --dir {repo}")
        );
        let end: Value = serde_json::from_slice(&stdout).expect("json");
        assert_eq!(end["state"], "stopped");
        assert_eq!(end["exit"], code);
        // The session was not stopped and still holds its claim.
        assert!(
            Command::new("kill")
                .args(["-0", &pid.to_string()])
                .status()
                .expect("kill -0")
                .success(),
            "the session is still alive"
        );
        assert_eq!(world.claim("t1", DRIVER_B), Some(3));
        world.open_gate("t1");
        let done = world.run(&["wait", "p", "t1", "--dir", &repo]);
        assert_eq!(done.status.code(), Some(0), "{}", text(&done.stderr));
    }
}

#[test]
fn a_held_report_exits_10_and_a_done_report_0() {
    let world = World::new("held");
    use_fake(
        &world,
        "#!/bin/sh\nsid=\"\"; prev=\"\"\nfor a in \"$@\"; do [ \"$prev\" = \"--session-id\" ] && sid=\"$a\"; prev=\"$a\"; done\nprintf '{\"type\":\"result\",\"is_error\":false,\"session_id\":\"%s\",\"result\":\"HELD no secret\"}\\n' \"$sid\"\nexit 0\n",
    );
    assert_eq!(world.claim("t1", DRIVER_A), Some(0));
    let launched = world
        .spawn_launch("t1", DRIVER_A)
        .wait_with_output()
        .expect("launch");
    assert_eq!(
        launched.status.code(),
        Some(0),
        "{}",
        text(&launched.stderr)
    );
    let repo = world.repo();
    let out = world.run(&["wait", "p", "t1", "--dir", &repo, "--json"]);
    assert_eq!(out.status.code(), Some(10), "{}", text(&out.stderr));
    let end: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(end["state"], "bad");
    assert_eq!(end["detail"]["report"]["kind"], "held");
    assert!(end.get("rerun").is_none(), "{end}");
}

#[cfg(unix)]
#[test]
fn a_signal_during_the_exit_status_settle_stops_the_wait() {
    let world = World::new("signal-settle");
    std::fs::write(world.out.join("p_t1.linger"), "").expect("linger");
    // The linger holds the session 3 s after its result; the status is
    // written only then, so `wait` sits in its settle meanwhile.
    running_session(&world, "t1");
    let repo = world.repo();
    let waiter = Watched::spawn(&world, &["wait", "p", "t1", "--dir", &repo, "--json"]);
    waiter.await_stderr(&world, "greenlift: waiting for t1");
    world.open_gate("t1");
    waiter.await_stderr(&world, "waiting up to");
    waiter.signal("TERM");
    let (status, stdout, stderr) = waiter.finish();
    assert_eq!(status, Some(143), "{stderr}");
    assert!(last_line(stderr.as_bytes()).starts_with("rerun: greenlift programme wait p t1"));
    assert!(!stderr.contains("report is unchecked"), "{stderr}");
    assert!(stderr.contains("has ended"), "{stderr}");
    assert!(stderr.contains("released leftover claim"), "{stderr}");
    let end: Value = serde_json::from_slice(&stdout).expect("json");
    assert_eq!(end["detail"]["ended"], true, "{end}");
}

#[test]
fn the_exit_status_settle_is_cut_to_the_cap() {
    let world = World::new("settle-cap");
    std::fs::write(world.out.join("p_t1.linger"), "").expect("linger");
    running_session(&world, "t1");
    world.open_gate("t1");
    let repo = world.repo();
    let started = Instant::now();
    let out = world.run(&["wait", "p", "t1", "--dir", &repo, "--wait", "1"]);
    // The session lingers 3 s after its result; the 30 s settle would
    // outlast the cap, so the report is read without a status.
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("report is unchecked"),
        "{}",
        text(&out.stderr)
    );
}
