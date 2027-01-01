//! `greenlift programme launch`: the driver's claim is handed to a fresh
//! session id and the ticket runs as its own session, through the real
//! binary on a fixture repository with a fake launcher (`GREENLIFT_LAUNCHER`)
//! standing in for `claude`. Every run uses a scratch `GREENLIFT_STATE_DIR`.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use greenlift_core::git::git_command;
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
if [ -n "$FAKE_OWN_CLAIM" ]; then
  printf '%s' "${GREENLIFT_DRIVE_PASS-absent}" > "$out/drive-pass"
  "$GREENLIFT_BIN" programme claim p t2 > /dev/null 2> "$out/own-claim.err"
  echo $? > "$out/own-claim.exit"
  "$GREENLIFT_BIN" programme claim p t2 --session sess-other > /dev/null 2> "$out/other-claim.err"
  echo $? > "$out/other-claim.exit"
fi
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

    /// The `owner` calls the fake greenbelay logged, `<pwd>|<args>` each.
    fn owner_calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.owner_log())
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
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

    fn launch_args(&self) -> Vec<String> {
        vec![
            "launch".into(),
            "p".into(),
            "t2".into(),
            "--dir".into(),
            self.repo().to_str().expect("utf8").into(),
            "--driver".into(),
            DRIVER.into(),
        ]
    }

    fn launch(&self, extra: &[&str], env: &[(&str, &str)]) -> Output {
        let mut args = self.launch_args();
        args.extend(extra.iter().map(|s| (*s).to_string()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut command = self.command(&args);
        for (key, value) in env {
            command.env(key, value);
        }
        command.output().expect("greenlift runs")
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

    fn argv(&self) -> Vec<String> {
        std::fs::read_to_string(self.out.join("argv"))
            .expect("argv")
            .split('\0')
            .filter(|arg| !arg.is_empty())
            .map(str::to_string)
            .collect()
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

fn session_of(argv: &[String]) -> String {
    let at = argv
        .iter()
        .position(|a| a == "--session-id")
        .expect("--session-id");
    argv[at + 1].clone()
}

#[test]
fn a_launch_hands_the_claim_to_the_session_and_prints_its_report() {
    let world = World::new("done");
    world.claim("t2", DRIVER);
    world.result("worked\nDONE https://example.com/pull/7", false);
    let out = world.launch(
        &["--json"],
        &[
            ("CLAUDE_CODE_OAUTH_TOKEN", "tok"),
            ("CLAUDE_CODE_SESSION_ID", DRIVER),
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));

    let argv = world.argv();
    let session = session_of(&argv);
    assert_eq!(session.len(), 36, "{session}");
    assert_eq!(argv[0], "-p");
    let brief = &argv[1];
    assert!(
        brief.contains(DRIVER) && brief.contains(&session),
        "{brief}"
    );
    assert!(brief.contains("prog/p/t2"), "{brief}");
    for pair in [
        ["--output-format", "json"],
        ["--permission-mode", "bypassPermissions"],
        ["-n", "p/t2"],
    ] {
        assert!(
            argv.windows(2).any(|w| w[0] == pair[0] && w[1] == pair[1]),
            "{pair:?} in {argv:?}"
        );
    }

    // While the fake ran, the claim was the session's.
    let during: Value = serde_json::from_str(
        &std::fs::read_to_string(world.out.join("session.json")).expect("session.json"),
    )
    .expect("json");
    assert_eq!(during["programme"]["ticket"], "t2", "{during}");
    assert_eq!(during["programme"]["kind"], "work", "{during}");

    let env = std::fs::read_to_string(world.out.join("env")).expect("env");
    assert!(env.contains("CLAUDE_CODE_OAUTH_TOKEN=tok"), "{env}");
    assert!(!env.contains("CLAUDE_CODE_SESSION_ID="), "{env}");
    assert!(
        env.contains(&format!("GREENLIFT_SESSION_ID={session}")),
        "{env}"
    );
    assert!(
        env.contains(&format!("GREENLIFT_DRIVER_SESSION={DRIVER}")),
        "{env}"
    );

    let line: Value = serde_json::from_slice(&out.stdout).expect("one JSON line");
    assert_eq!(line["session"], session.as_str());
    assert_eq!(line["driver"], DRIVER);
    assert_eq!(line["exit"], 0);
    assert_eq!(line["report"]["kind"], "done");
    assert_eq!(line["report"]["text"], "DONE https://example.com/pull/7");

    // The leftover claim is released, and the driver holds nothing.
    let stderr = text(&out.stderr);
    assert!(stderr.contains("released leftover claim"), "{stderr}");
    assert_eq!(world.holds(&session)["programme"], Value::Null);
    assert_eq!(world.holds(DRIVER)["programme"], Value::Null);

    // The record left on disk, after the write with the pid, is dated by one
    // clock reading.
    let records = launch_records(&world);
    let [record] = records.as_slice() else {
        panic!("one record: {records:?}");
    };
    assert!(record["pid"].is_u64(), "{record}");
    let ms = record["launched_at_ms"].as_i64().expect("launched_at_ms");
    assert_eq!(
        Some(ms.div_euclid(1000)),
        record["launched_at"].as_i64(),
        "{record}"
    );
    let age = chrono::Utc::now().timestamp_millis() - ms;
    assert!((0..3_600_000).contains(&age), "in milliseconds: {record}");

    let file = world.state.join("launches").join(format!("{session}.json"));
    let mode = std::fs::metadata(&file)
        .expect("result file")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_held_report_exits_0_in_text() {
    let world = World::new("held");
    world.claim("t2", DRIVER);
    world.result("HELD needs a secret", false);
    let out = world.launch(&[], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.starts_with("p t2 "), "{stdout}");
    assert!(stdout.ends_with(": HELD needs a secret\n"), "{stdout}");
}

#[test]
fn no_report_an_error_or_a_failed_exit_is_exit_4() {
    for (tag, result_text, is_error, exit, session_id) in [
        ("none", "I did things", false, "0", "SESSION"),
        ("error", "DONE x", true, "0", "SESSION"),
        ("exit", "DONE x", false, "3", "SESSION"),
        ("foreign", "DONE x", false, "0", "another-session"),
    ] {
        let world = World::new(&format!("noreport-{tag}"));
        world.claim("t2", DRIVER);
        world.result_as(result_text, is_error, session_id);
        let out = world.launch(&[], &[("FAKE_EXIT", exit)]);
        assert_eq!(out.status.code(), Some(4), "{tag}: {}", text(&out.stderr));
        let stdout = text(&out.stdout);
        assert!(stdout.contains("ended without a report"), "{tag}: {stdout}");
        let stderr = text(&out.stderr);
        assert!(stderr.contains("next: claude --resume "), "{tag}: {stderr}");
        assert!(stderr.contains("prog/p/t2"), "{tag}: {stderr}");
    }
}

#[test]
fn a_claim_that_is_not_the_drivers_is_refused_and_nothing_runs() {
    let world = World::new("other");
    world.claim("t2", "sess-other");
    let out = world.launch(&["--json"], &[]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("is held by sess-oth"), "{stderr}");
    assert!(!world.fake_ran());
    assert_eq!(world.holds("sess-other")["programme"]["ticket"], "t2");

    let unclaimed = World::new("unclaimed");
    let out = unclaimed.launch(&[], &[]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert!(out.stdout.is_empty());
    let stderr = text(&out.stderr);
    assert!(stderr.contains("is not claimed"), "{stderr}");
    assert!(
        stderr.contains("next: greenlift programme claim p t2"),
        "{stderr}"
    );
    assert!(!unclaimed.fake_ran());
}

#[test]
fn a_closed_ticket_or_no_driver_is_a_usage_error() {
    let world = World::new("usage");
    let mut args = world.launch_args();
    args[2] = "t1".into();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = world.run(&args);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let repo = world.repo();
    let out = world.run(&["launch", "p", "t2", "--dir", repo.to_str().expect("utf8")]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("--driver"),
        "{}",
        text(&out.stderr)
    );
    assert!(!world.fake_ran());
}

#[test]
fn a_missing_program_exits_1_and_releases_the_claim() {
    let world = World::new("missing");
    world.claim("t2", DRIVER);
    let missing = world.root.join("no-such-claude");
    let out = world.launch(
        &[],
        &[("GREENLIFT_LAUNCHER", missing.to_str().expect("utf8"))],
    );
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(out.stdout.is_empty());
    let stderr = text(&out.stderr);
    assert!(stderr.contains("could not start"), "{stderr}");
    assert!(
        stderr.contains("next: greenlift programme claim p t2"),
        "{stderr}"
    );
    // Neither the driver nor any session holds it: the driver claims again.
    world.claim("t2", DRIVER);
}

#[test]
fn a_held_lock_exits_1_and_nothing_runs() {
    let world = World::new("lock");
    world.claim("t2", DRIVER);
    let lock = find_lock(&world.state.join("claims")).expect("a programme lock file");
    let _held = greenlift_core::procs::LockFile::try_acquire(&lock)
        .expect("lock opens")
        .expect("lock is free");
    let out = world.launch(&[], &[]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("next: greenlift programme launch p t2"),
        "{}",
        text(&out.stderr)
    );
    assert!(!world.fake_ran());
}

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
fn a_killed_launcher_leaves_the_session_running_with_its_claim() {
    let world = World::new("killed");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/8", false);
    let args = world.launch_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut launcher = world
        .command(&args)
        .env("FAKE_SLEEP", "3")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("launch");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !world.out.join("session.json").exists() {
        assert!(Instant::now() < deadline, "the fake never started");
        std::thread::sleep(Duration::from_millis(50));
    }
    let session = session_of(&world.argv());
    launcher.kill().expect("kill the launcher");
    launcher.wait().expect("reaped");
    assert_eq!(world.holds(&session)["programme"]["ticket"], "t2");
    while !world.out.join("done").exists() {
        assert!(Instant::now() < deadline, "the fake did not finish");
        std::thread::sleep(Duration::from_millis(50));
    }
    let file = world.state.join("launches").join(format!("{session}.json"));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let written = std::fs::read_to_string(&file).unwrap_or_default();
        if written.contains("pull/8") {
            break;
        }
        assert!(Instant::now() < deadline, "result file: {written}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_stopped_orchestrator_refuses_a_launch_and_keeps_the_claim() {
    let world = World::new("stopped");
    world.claim("t2", DRIVER);
    let mut command = Command::new(BIN);
    command.env("GREENLIFT_STATE_DIR", &world.state).args([
        "orchestrator",
        "stop",
        "--reason",
        "maintenance",
    ]);
    let out = command.output().expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("orchestrator stopped (person)"));

    let out = world.launch(&[], &[]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("orchestrator stopped (person): maintenance"),
        "{stderr}"
    );
    assert!(
        stderr.contains("lift with: greenlift orchestrator start"),
        "{stderr}"
    );
    assert!(!world.fake_ran());
    assert_eq!(world.holds(DRIVER)["programme"]["ticket"], "t2");

    let out = Command::new(BIN)
        .env("GREENLIFT_STATE_DIR", &world.state)
        .args(["orchestrator", "start"])
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("orchestrator started"));
    let events =
        std::fs::read_to_string(world.state.join("orchestrator/events.jsonl")).expect("events");
    assert_eq!(events.lines().count(), 1, "{events}");
    assert!(events.contains("kill_switch_tripped"));
}

#[test]
fn a_launcher_program_records_the_session_as_an_actor_with_its_resume_command() {
    let world = World::new("actor");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/8", false);
    let out = world.launch(
        &[],
        &[("GREENLIFT_LAUNCHER_RESUME", "kubectl-ate resume {session}")],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let session = session_of(&world.argv());
    let file = world
        .state
        .join("launches")
        .join(format!("{session}.launch.json"));
    let record: Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("record")).expect("json");
    assert_eq!(record["actor"], true, "{record}");
    assert_eq!(
        record["resume"],
        format!("kubectl-ate resume {session}"),
        "{record}"
    );
}

// --- fleet-orchestrator t30: a paused programme starts no session ---

const APPROVED: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\n+++\n";
const PAUSED_UNTIL_2999: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\npause = { reason = \"laptop saturated\", until = \"2999-01-01\" }\n+++\n";
const PAUSE_LIFTED_2000: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\npause = { reason = \"laptop saturated\", until = \"2000-01-01\" }\n+++\n";
const PAUSED_LINE: &str = "p is paused: laptop saturated (until 2999-01-01)";

impl World {
    /// Rewrites the map's front matter in the working tree (no origin: the
    /// commands read the working tree).
    fn front_matter(&self, block: &str) {
        let path = self.repo().join("docs/programmes/p/map.md");
        std::fs::write(path, format!("{block}{MAP}")).expect("map");
    }

    /// How many files the launches directory holds.
    fn launch_files(&self) -> usize {
        std::fs::read_dir(self.state.join("launches")).map_or(0, Iterator::count)
    }

    /// What `claim` prints on stderr for `session` on this map now.
    fn claim_stderr(&self, id: &str, session: &str) -> String {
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
        assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
        text(&out.stderr)
    }
}

/// The lines every paused launch prints: the pause line first, the
/// `nothing started` line last, no colour, nothing on stdout.
fn assert_paused_refusal(out: &Output) -> Vec<String> {
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    let stderr = text(&out.stderr);
    assert!(!stderr.contains('\u{1b}'), "{stderr}");
    let lines: Vec<String> = stderr.lines().map(str::to_string).collect();
    assert_eq!(
        lines.first().map(String::as_str),
        Some(PAUSED_LINE),
        "{stderr}"
    );
    let last = lines.last().expect("a line");
    assert!(last.starts_with("greenlift: "), "{stderr}");
    assert!(last.contains(" p t2: nothing started"), "{stderr}");
    assert!(
        last.ends_with("; do not retry until the pause lifts"),
        "{stderr}"
    );
    lines
}

#[test]
fn a_hand_launch_on_a_map_the_tick_drives_starts_nothing() {
    let world = World::new("tick-driven");
    world.front_matter(APPROVED);
    world.claim("t2", DRIVER);
    let args = world.launch_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut command = world.command(&args);
    command.env_remove("GREENLIFT_DRIVE_PASS");
    let out = command.output().expect("greenlift runs");
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    let err = text(&out.stderr);
    assert!(err.contains("p is driven by the tick"), "{err}");
    assert!(err.contains("nothing started"), "{err}");
    assert!(!world.fake_ran());
    assert_eq!(world.launch_files(), 0);
    // The driver's claim is untouched: the pass's own launch still starts it.
    let out = world.launch(&[], &[]);
    assert!(world.fake_ran(), "{}", text(&out.stderr));
}

#[test]
fn a_session_the_tick_launched_refreshes_its_own_claim_and_no_other_session_may() {
    let world = World::new("own-claim");
    world.front_matter(APPROVED);
    // The pass claims and launches; the session then claims for itself.
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let out = world.launch(&[], &[("FAKE_OWN_CLAIM", "1")]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let recorded = |name: &str| {
        std::fs::read_to_string(world.out.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    assert_eq!(recorded("drive-pass"), "absent");
    let own = recorded("own-claim.err");
    assert_eq!(recorded("own-claim.exit").trim(), "0", "{own}");
    assert!(own.contains("refreshed your claim"), "{own}");
    let other = recorded("other-claim.err");
    assert_eq!(recorded("other-claim.exit").trim(), "8", "{other}");
    assert!(other.contains("p is driven by the tick"), "{other}");
}

#[test]
fn a_paused_map_starts_nothing_and_releases_the_drivers_claim() {
    let world = World::new("paused");
    world.front_matter(APPROVED);
    world.claim("t2", DRIVER);
    world.front_matter(PAUSED_UNTIL_2999);

    let out = world.launch(&[], &[]);
    let lines = assert_paused_refusal(&out);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[1].contains("nothing started; released the claim of sess-driver; do not retry"),
        "{lines:?}"
    );
    assert!(!world.fake_ran());
    assert_eq!(world.launch_files(), 0);
    assert!(
        world.holds(DRIVER)["programme"].is_null(),
        "{}",
        world.holds(DRIVER)
    );
    // The first line is the one `claim` prints on the same map.
    assert_eq!(
        world.claim_stderr("t2", "sess-later").lines().next(),
        Some(PAUSED_LINE)
    );
}

#[test]
fn a_paused_map_leaves_another_sessions_claim_alone() {
    let world = World::new("paused-other");
    world.front_matter(APPROVED);
    world.claim("t2", "sess-other");
    world.front_matter(PAUSED_UNTIL_2999);

    let out = world.launch(&[], &[]);
    let lines = assert_paused_refusal(&out);
    assert!(
        !lines.iter().any(|line| line.contains("released")),
        "{lines:?}"
    );
    assert!(!world.fake_ran());
    assert_eq!(world.launch_files(), 0);
    assert_eq!(world.holds("sess-other")["programme"]["ticket"], "t2");
}

#[test]
fn a_paused_map_with_no_claim_starts_nothing() {
    let world = World::new("paused-none");
    world.front_matter(PAUSED_UNTIL_2999);
    let out = world.launch(&[], &[]);
    let lines = assert_paused_refusal(&out);
    assert!(
        !lines.iter().any(|line| line.contains("released")),
        "{lines:?}"
    );
    assert!(!world.fake_ran());
}

#[test]
fn a_paused_map_still_refuses_a_closed_ticket_as_usage() {
    let world = World::new("paused-closed");
    world.front_matter(PAUSED_UNTIL_2999);
    let mut args = world.launch_args();
    args[2] = "t1".into();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = world.run(&args);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(
        !text(&out.stderr).contains("is paused"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_pause_wins_over_a_stopped_orchestrator() {
    let world = World::new("paused-stopped");
    world.front_matter(APPROVED);
    world.claim("t2", DRIVER);
    world.front_matter(PAUSED_UNTIL_2999);
    let out = Command::new(BIN)
        .env("GREENLIFT_STATE_DIR", &world.state)
        .args(["orchestrator", "stop", "--reason", "maintenance"])
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.state.join("orchestrator/stop.json").is_file());

    let out = world.launch(&[], &[]);
    let lines = assert_paused_refusal(&out);
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("orchestrator stopped")),
        "{lines:?}"
    );
    assert!(
        lines[1].contains("released the claim of sess-driver"),
        "{lines:?}"
    );
    assert!(!world.fake_ran());
}

#[test]
fn a_failed_release_keeps_the_pause_line_first_and_says_nothing_released() {
    let world = World::new("paused-locked");
    world.front_matter(APPROVED);
    world.claim("t2", DRIVER);
    world.front_matter(PAUSED_UNTIL_2999);
    let lock = find_lock(&world.state.join("claims")).expect("a programme lock file");
    let _held = greenlift_core::procs::LockFile::try_acquire(&lock)
        .expect("lock opens")
        .expect("lock is free");

    let out = world.launch(&[], &[]);
    let lines = assert_paused_refusal(&out);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines[1].starts_with("greenlift: warning: could not release the claim of sess-driver"),
        "{lines:?}"
    );
    assert!(!lines[2].contains("released"), "{lines:?}");
    assert!(!world.fake_ran());
    assert_eq!(world.holds(DRIVER)["programme"]["ticket"], "t2");
}

#[test]
fn a_lifted_pause_launches_as_before() {
    let world = World::new("pause-lifted");
    world.front_matter(APPROVED);
    world.claim("t2", DRIVER);
    world.front_matter(PAUSE_LIFTED_2000);
    world.result("DONE https://example.test/pr/1", false);
    let out = world.launch(&[], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        !text(&out.stderr).contains("is paused"),
        "{}",
        text(&out.stderr)
    );
    assert!(world.fake_ran());
}

#[test]
fn launches_reads_a_detached_sessions_last_tool_call_from_its_transcript() {
    let world = World::new("heartbeat");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/9", false);
    let config = world.root.join("claude");
    let line = serde_json::json!({
        "type": "assistant",
        "timestamp": "2026-12-10T10:05:00Z",
        "message": {"content": [{"type": "tool_use", "name": "Bash",
            "input": {"command": "curl -H ghp_secret", "description": "Run the suite"}}]},
    })
    .to_string();
    let config_str = config.to_str().expect("utf8");
    let out = world.launch(
        &["--detach"],
        &[
            ("CLAUDE_CONFIG_DIR", config_str),
            ("FAKE_TRANSCRIPT", &line),
            ("FAKE_SLEEP", "8"),
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    // `GREENLIFT_LAUNCHER` records the session as a cluster actor, whose
    // transcript is never read here; the fake stands for a local session.
    let records = world.state.join("launches");
    let record = std::fs::read_dir(&records)
        .expect("launches dir")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.to_string_lossy().ends_with(".launch.json"))
        .expect("a launch record");
    let mut json: Value =
        serde_json::from_str(&std::fs::read_to_string(&record).expect("record")).expect("json");
    assert_eq!(json["actor"], true, "{json}");
    json["actor"] = Value::Bool(false);
    std::fs::write(&record, json.to_string()).expect("rewrite");
    let repo = world.repo();
    let list = |extra: &[&str]| {
        let mut args = vec![
            "launches",
            "p",
            "--dir",
            repo.to_str().expect("utf8"),
            "--no-fetch",
            "--driver",
            DRIVER,
        ];
        args.extend_from_slice(extra);
        world
            .command(&args)
            .env("CLAUDE_CONFIG_DIR", &config)
            .output()
            .expect("greenlift runs")
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let row = loop {
        let out = list(&["--json"]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let rows: Value = serde_json::from_slice(&out.stdout).expect("json");
        let row = rows[0].clone();
        if !row["heartbeat"].is_null() {
            break row;
        }
        assert!(
            Instant::now() < deadline,
            "no heartbeat: {row}; transcripts: {:?}; fake env has CLAUDE_CONFIG_DIR: {}",
            std::fs::read_dir(config.join("projects/x"))
                .map(|dir| dir.flatten().map(|e| e.path()).collect::<Vec<_>>())
                .ok(),
            std::fs::read_to_string(world.out.join("env"))
                .unwrap_or_default()
                .contains("CLAUDE_CONFIG_DIR=")
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(row["state"], "running", "{row}");
    assert_eq!(row["heartbeat"]["tool"], "Bash (Run the suite)", "{row}");
    assert_eq!(row["heartbeat"]["at"], 1_796_897_100, "{row}");
    let listed = text(&list(&[]).stdout);
    assert!(listed.contains("· last Bash (Run the suite), "), "{listed}");
    assert!(!listed.contains("ghp_secret"), "{listed}");
    assert_eq!(listed.trim_end().split('\t').count(), 4, "{listed}");
    if let Some(pid) = row["pid"].as_u64() {
        let _ = Command::new("kill").arg(pid.to_string()).status(); // the fake also exits on its own after FAKE_SLEEP
    }
}

#[test]
fn launches_prints_the_end_line_and_resume_command_after_the_follower_ended() {
    let world = World::new("follower-end");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/11", false);
    let out = world.launch(&[], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let session = session_of(&world.argv());
    let followed = world
        .command(&["follow", &session, "--cwd", "/work/tree"])
        .env_remove("HERDR_PANE_ID")
        .output()
        .expect("greenlift runs");
    assert_eq!(
        followed.status.code(),
        Some(0),
        "{}",
        text(&followed.stderr)
    );
    let shown = text(&followed.stdout);
    assert!(
        shown.contains("DONE https://example.com/pull/11"),
        "{shown}"
    );
    let resume = format!("cd /work/tree && claude --resume {session}");
    assert!(shown.contains(&resume), "{shown}");
    let repo = world.repo();
    let listed = world
        .command(&[
            "launches",
            "p",
            "--dir",
            repo.to_str().expect("utf8"),
            "--no-fetch",
            "--driver",
            DRIVER,
        ])
        .output()
        .expect("greenlift runs");
    assert_eq!(listed.status.code(), Some(0), "{}", text(&listed.stderr));
    let row = text(&listed.stdout);
    assert!(row.contains("DONE https://example.com/pull/11"), "{row}");
    assert!(row.contains(&resume), "{row}");
    assert_eq!(row.trim_end().split('\t').count(), 4, "{row}");
}

fn repo_real(world: &World) -> String {
    std::fs::canonicalize(world.repo())
        .expect("repo")
        .display()
        .to_string()
}

fn launch_as_driver(world: &World, extra: &[&str], env: &[(&str, &str)]) -> Output {
    let mut all = vec![("CLAUDE_CODE_SESSION_ID", DRIVER)];
    all.extend_from_slice(env);
    world.launch(extra, &all)
}

#[test]
fn a_launch_by_the_driver_session_releases_its_owner_record_once() {
    let world = World::new("rel-ok");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let out = launch_as_driver(&world, &[], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        world.owner_calls(),
        vec![format!(
            "{}|owner release --ticket alpha/p/t2",
            repo_real(&world)
        )]
    );
    assert!(
        !text(&out.stderr).contains("did not release"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_launch_by_another_or_no_host_session_never_asks_greenbelay() {
    let world = World::new("rel-other");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let out = world.launch(&[], &[("CLAUDE_CODE_SESSION_ID", "someone-else")]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.owner_calls().is_empty());
    let world = World::new("rel-none");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let out = world.launch(&[], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.owner_calls().is_empty());
}

#[test]
fn a_refused_handover_never_asks_greenbelay() {
    let world = World::new("rel-refused");
    world.claim("t2", "sess-other");
    let out = launch_as_driver(&world, &[], &[]);
    assert_ne!(out.status.code(), Some(0));
    assert!(!world.fake_ran());
    assert!(world.owner_calls().is_empty());
}

#[test]
fn without_greenbelay_a_launch_says_nothing_about_it() {
    let world = World::new("rel-absent");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let out = launch_as_driver(&world, &[], &[("PATH", "/usr/bin:/bin")]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        !text(&out.stderr).contains("greenbelay"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_refusing_greenbelay_warns_once_and_the_launch_still_runs() {
    let world = World::new("rel-exit3");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let out = launch_as_driver(&world, &[], &[("FAKE_OWNER_EXIT", "3")]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.fake_ran());
    let err = text(&out.stderr);
    assert_eq!(err.matches("did not release").count(), 1, "{err}");
    assert!(err.contains(
        "greenlift: warning: greenbelay did not release alpha/p/t2 for the driver: held by another session (exit 3)"
    ), "{err}");
}

#[test]
fn a_greenbelay_that_hangs_is_stopped_at_the_deadline() {
    let world = World::new("rel-hang");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let started = Instant::now();
    let out = launch_as_driver(&world, &[], &[("FAKE_OWNER_SLEEP", "30")]);
    // Under the 30 s of the fake; the 5 s deadline plus a loaded machine's git.
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("(no answer in 5 s)"),
        "{}",
        text(&out.stderr)
    );
    let pid =
        std::fs::read_to_string(format!("{}.pid", world.owner_log().display())).expect("pid file");
    let alive = Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(Stdio::null())
        .status()
        .expect("kill")
        .success();
    assert!(
        !alive,
        "the fake greenbelay {} outlived the deadline",
        pid.trim()
    );
}

#[test]
fn the_release_holds_no_programme_lock() {
    let world = World::new("rel-lock");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let args = world.launch_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut command = world.command(&args);
    command
        .env("CLAUDE_CODE_SESSION_ID", DRIVER)
        .env("FAKE_OWNER_SLEEP", "3")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn().expect("launch starts");
    let pid_file = format!("{}.pid", world.owner_log().display());
    let deadline = Instant::now() + Duration::from_secs(10);
    while !Path::new(&pid_file).exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(Path::new(&pid_file).exists(), "the release never started");
    let repo = world.repo();
    let started = Instant::now();
    let out = world.run(&[
        "claim",
        "p",
        "t2",
        "--dir",
        repo.to_str().expect("utf8"),
        "--session",
        "sess-other",
    ]);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    // Refused under the lock (the ticket session holds t2): exit 3, fast.
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    child.wait().expect("launch ends");
}

/// A host of one place, taken by another programme's ticket.
impl World {
    fn fill_the_host(&self) -> [(&'static str, &'static str); 2] {
        let dir = self.state.join("claims/elsewhere/q");
        std::fs::create_dir_all(&dir).expect("claims");
        std::fs::write(dir.join("t9.toml"), "not a claim").expect("claim");
        [
            ("GREENGATE_HOST_SLOTS", "1"),
            ("GREENLIFT_DRIVE_SESSION_HEADROOM", "0"),
        ]
    }

    /// `launch` as a person runs it: outside a drive pass.
    fn launch_by_hand(&self, extra: &[&str]) -> Command {
        let mut args = self.launch_args();
        args.extend(extra.iter().map(|s| (*s).to_string()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut command = self.command(&args);
        command.env_remove("GREENLIFT_DRIVE_PASS");
        command
    }
}

#[test]
fn a_hand_launch_at_the_cap_is_refused_and_keeps_the_drivers_claim() {
    let world = World::new("hand-full");
    world.claim("t2", DRIVER);
    let full = world.fill_the_host();
    let out = world
        .launch_by_hand(&["--model", "opus", "--detach"])
        .envs(full)
        .output()
        .expect("greenlift runs");
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{stderr}");
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    assert!(
        stderr.contains("host full (1 of 1); see greenlift programme watch --all"),
        "{stderr}"
    );
    let retry = stderr
        .lines()
        .find(|line| line.starts_with("next: greenlift programme launch p t2 --dir "))
        .unwrap_or_else(|| panic!("no retry: {stderr}"));
    assert!(
        retry.ends_with(&format!("--driver {DRIVER} --model opus --detach")),
        "{retry}"
    );
    assert!(
        stderr.contains("greenlift programme release p t2 --dir "),
        "{stderr}"
    );
    assert_eq!(world.holds(DRIVER)["programme"]["ticket"], "t2");
    assert!(!world.fake_ran(), "nothing may start");
}

#[test]
fn a_json_hand_launch_at_the_cap_prints_the_refusal_facts() {
    let world = World::new("hand-full-json");
    world.claim("t2", DRIVER);
    let full = world.fill_the_host();
    let out = world
        .launch_by_hand(&["--detach", "--json"])
        .envs(full)
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    let facts: Value = serde_json::from_slice(&out.stdout).expect("one JSON line");
    assert_eq!(facts["stopped"], "host_full", "{facts}");
    assert_eq!(facts["sessions"], 1, "{facts}");
    assert_eq!(facts["cap"], 1, "{facts}");
}

#[test]
fn every_line_a_hand_launch_says_about_a_bad_machine_toml_is_headed() {
    let world = World::new("headed-toml");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    std::fs::create_dir_all(world.root.join("config")).expect("config");
    std::fs::write(world.root.join("config/machine.toml"), "not toml [").expect("machine.toml");
    let out = world.launch_by_hand(&[]).output().expect("greenlift runs");
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(world.fake_ran());
    let warnings = stderr
        .lines()
        .filter(|line| line.starts_with("greenlift: warning: "))
        .count();
    assert!(warnings >= 2, "{stderr}");
    for line in stderr.lines() {
        assert!(line.starts_with("greenlift: "), "{line:?} in {stderr}");
    }
}

/// `host_place.rs` prints on stderr only through the drive's head functions.
#[test]
fn host_place_writes_stderr_only_through_the_head_functions() {
    let source = include_str!("../src/cli/programme/host_place.rs");
    for raw in ["eprintln!", "eprint!", "stderr()", "say("] {
        assert!(!source.contains(raw), "host_place.rs holds {raw}");
    }
}

#[test]
fn a_launch_inside_a_pass_takes_no_second_place() {
    let world = World::new("pass-full");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let full = world.fill_the_host();
    let out = world.launch(&[], &full);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.fake_ran());
}

#[test]
fn a_waiting_hand_launch_leaves_the_starts_lock_free() {
    let world = World::new("hand-lock");
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/7", false);
    let mut child = world
        .launch_by_hand(&[])
        .env("FAKE_SLEEP", "3")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("launch");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !world.out.join("session.json").exists() {
        assert!(Instant::now() < deadline, "the fake never started");
        std::thread::sleep(Duration::from_millis(50));
    }
    let starts = world.state.join("orchestrator/starts.lock");
    let lock = greenlift_core::procs::LockFile::try_acquire(&starts).expect("opens");
    assert!(!world.out.join("done").exists(), "the session still runs");
    assert!(
        lock.is_some(),
        "the launch held starts.lock over its session"
    );
    drop(lock);
    assert!(child.wait().expect("ends").success());
}

/// Runs a hand launch while the test holds `starts.lock`, calls `meanwhile`
/// once it says it waits, then lets the lock go: what it printed on stderr,
/// and its end.
fn launch_through_the_starts_wait(world: &World, meanwhile: impl FnOnce(u32)) -> (String, Output) {
    let dir = world.state.join("orchestrator");
    std::fs::create_dir_all(&dir).expect("orchestrator dir");
    let held = greenlift_core::procs::LockFile::try_acquire_private(&dir.join("starts.lock"))
        .expect("lock io")
        .expect("free");
    let mut child = world
        .launch_by_hand(&["--detach"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launch");
    let mut stderr = std::io::BufReader::new(child.stderr.take().expect("stderr"));
    let mut said = String::new();
    while !said.contains("waiting up to") {
        let read = std::io::BufRead::read_line(&mut stderr, &mut said).expect("stderr");
        assert!(read > 0, "it never waited: {said}");
    }
    meanwhile(child.id());
    drop(held);
    std::io::Read::read_to_string(&mut stderr, &mut said).expect("stderr");
    (said, child.wait_with_output().expect("ends"))
}

#[test]
fn a_stop_set_during_the_wait_for_the_starts_lock_starts_nothing() {
    let world = World::new("hand-stopped-waiting");
    world.claim("t2", DRIVER);
    let (said, out) = launch_through_the_starts_wait(&world, |_| {
        greenlift_programme::programme::orchestrator::write_stop(
            &world.state,
            &greenlift_programme::programme::orchestrator::Stop {
                source: greenlift_programme::programme::orchestrator::Source::Person,
                reason: "maintenance".to_string(),
                at: String::new(),
                day: String::new(),
                spend_micros: None,
                ceiling_micros: None,
                shared: false,
            },
        )
        .expect("stop");
    });
    assert_eq!(out.status.code(), Some(3), "{said}");
    assert!(
        said.contains("orchestrator stopped (person): maintenance"),
        "{said}"
    );
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    assert_eq!(world.holds(DRIVER)["programme"]["ticket"], "t2");
    assert_eq!(world.launch_files(), 0);
    assert!(!world.fake_ran(), "nothing may start");
}

/// machine.toml with a `[drive.cluster.alpha]` entry running `launcher`.
fn cluster_entry(world: &World, launcher: &Path) {
    let config = world.root.join("config");
    std::fs::create_dir_all(&config).expect("config");
    std::fs::write(
        config.join("machine.toml"),
        format!(
            "schema_version = 1\n\n[drive.cluster.alpha]\nlauncher = \"{}\"\nfork = \"bot/alpha\"\nresume = \"continue {{session}}\"\n",
            launcher.display()
        ),
    )
    .expect("machine.toml");
}

fn launch_records(world: &World) -> Vec<Value> {
    std::fs::read_dir(world.state.join("launches"))
        .map(|entries| {
            entries
                .map(|entry| entry.expect("entry").path())
                .filter(|path| path.to_string_lossy().ends_with(".launch.json"))
                .map(|path| {
                    serde_json::from_slice(&std::fs::read(path).expect("record")).expect("json")
                })
                .collect()
        })
        .unwrap_or_default()
}

fn launches_row(world: &World) -> (Value, String) {
    let repo = world.repo();
    let dir = repo.to_str().expect("utf8");
    let json = world.run(&["launches", "p", "--dir", dir, "--json"]);
    assert_eq!(json.status.code(), Some(0), "{}", text(&json.stderr));
    let rows: Value = serde_json::from_slice(&json.stdout).expect("json");
    let plain = world.run(&["launches", "p", "--dir", dir]);
    (rows[0].clone(), text(&plain.stdout))
}

#[test]
fn a_cluster_launch_with_no_entry_exits_2_and_leaves_the_claim() {
    let world = World::new("noentry");
    world.claim("t2", DRIVER);
    let out = world.launch(&["--cluster"], &[]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("no [drive.cluster.alpha] launcher in ")
            && stderr.contains("add it, or launch without --cluster"),
        "{stderr}"
    );
    assert!(!world.fake_ran());
    assert!(launch_records(&world).is_empty());
    assert!(world.holds(DRIVER).to_string().contains("t2"));
}

/// The seats of a hand `launch --cluster`: `seats` of them, no actor listed.
fn seats(world: &World, seats: u32) -> PathBuf {
    let config = world.root.join("config/machine.toml");
    let entry = std::fs::read_to_string(&config).expect("machine.toml");
    let resources = format!("schema_version = 1\n\n[resources]\ncluster_seats = {seats}\n");
    std::fs::write(&config, entry.replace("schema_version = 1\n", &resources)).expect("seats");
    let kate = world.root.join("kate");
    std::fs::write(&kate, "#!/bin/sh\necho 'NAME STATE'\n").expect("kate");
    std::fs::set_permissions(&kate, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    kate
}

#[test]
fn a_hand_cluster_launch_takes_a_seat_and_no_host_place() {
    for (tag, free, reason) in [
        (
            "hand-no-cap",
            None,
            "no [resources] cluster_seats in machine.toml",
        ),
        ("hand-seats-full", Some(0), "cluster full (0 of 0)"),
        ("hand-seat", Some(1), ""),
    ] {
        let world = World::new(tag);
        cluster_entry(&world, &world.fake);
        world.result("DONE https://example.com/pull/9", false);
        world.claim("t2", DRIVER);
        // The host is full in every case: a seat is all that is asked.
        let full = world.fill_the_host();
        let mut command = world.launch_by_hand(&["--cluster", "--json"]);
        command.envs(full);
        if let Some(free) = free {
            command.env("KATE", seats(&world, free));
        }
        let out = command.output().expect("greenlift runs");
        let stderr = text(&out.stderr);
        if reason.is_empty() {
            assert_eq!(out.status.code(), Some(0), "{stderr}");
            continue;
        }
        assert_eq!(out.status.code(), Some(3), "{stderr}");
        assert!(stderr.contains(reason), "{stderr}");
        assert!(stderr.contains(" --cluster --json"), "the retry: {stderr}");
        let facts: Value = serde_json::from_slice(&out.stdout).expect("one JSON line");
        assert_eq!(facts["stopped"], "cluster_full", "{facts}");
        assert_eq!(world.holds(DRIVER)["programme"]["ticket"], "t2");
        assert!(!world.fake_ran(), "nothing may start");
    }
}

#[test]
fn a_cluster_launch_is_refused_with_actor() {
    let world = World::new("clusteractor");
    let out = world.launch(&["--cluster", "--actor"], &[]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
}

#[test]
fn a_cluster_launch_runs_the_entry_and_reads_no_launcher_variable() {
    let world = World::new("clusterrun");
    cluster_entry(&world, &world.fake);
    world.claim("t2", DRIVER);
    world.result("DONE https://example.com/pull/9", false);
    let missing = world.root.join("no-such-claude");
    let out = world.launch(
        &["--cluster"],
        &[
            ("GREENLIFT_LAUNCHER", missing.to_str().expect("utf8")),
            ("GREENLIFT_LAUNCHER_RESUME", "environment {session}"),
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let session = session_of(&world.argv());
    let records = launch_records(&world);
    assert_eq!(records[0]["actor"], true);
    assert_eq!(records[0]["cluster"], true);
    assert_eq!(records[0]["resume"], format!("continue {session}"));
    let (row, plain) = launches_row(&world);
    assert_eq!(row["actor"], true);
    assert_eq!(row["cluster"], true);
    assert_eq!(row["unstarted"], false);
    assert!(plain.contains("\tcluster actor · "), "{plain}");
}

#[test]
fn an_unspawnable_cluster_launcher_exits_75_and_releases_the_claim() {
    let world = World::new("unspawnable");
    cluster_entry(&world, &world.root.join("no-such-launcher"));
    world.claim("t2", DRIVER);
    let out = world.launch(&["--cluster"], &[]);
    assert_eq!(out.status.code(), Some(75), "{}", text(&out.stderr));
    assert!(launch_records(&world).is_empty());
    assert!(!world.holds(DRIVER).to_string().contains("t2"));
    // The claim is free: the driver takes it again.
    world.claim("t2", DRIVER);
}

#[test]
fn exit_75_reads_as_unstarted_only_on_a_cluster_record() {
    for cluster in [true, false] {
        let world = World::new(if cluster { "tempfail" } else { "plain75" });
        let launcher = world.root.join("failing");
        std::fs::write(
            &launcher,
            "#!/bin/sh\necho 'setup: no atespace' >&2\nexit 75\n",
        )
        .expect("launcher");
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        cluster_entry(&world, &launcher);
        world.claim("t2", DRIVER);
        let out = if cluster {
            world.launch(&["--cluster", "--detach"], &[])
        } else {
            world.launch(
                &["--detach"],
                &[("GREENLIFT_LAUNCHER", launcher.to_str().expect("utf8"))],
            )
        };
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let session = launch_records(&world)[0]["session"]
            .as_str()
            .expect("session")
            .to_string();
        let exit = world.state.join(format!("launches/{session}.exit"));
        let deadline = Instant::now() + Duration::from_secs(20);
        while std::fs::read_to_string(&exit).map_or(true, |status| status.trim().is_empty()) {
            assert!(Instant::now() < deadline, "no exit status");
            std::thread::sleep(Duration::from_millis(20));
        }
        let (row, plain) = launches_row(&world);
        assert_eq!(row["unstarted"], cluster, "{row}");
        assert_eq!(
            row["reason"] == "no actor started: setup: no atespace",
            cluster,
            "{row}"
        );
        assert_eq!(
            plain.contains("cluster actor · no actor started"),
            cluster,
            "{plain}"
        );
    }
}

#[test]
fn a_signal_during_the_wait_for_the_starts_lock_says_what_is_left() {
    let world = World::new("hand-signal-waiting");
    world.claim("t2", DRIVER);
    // SIGTERM: a background run inherits SIGINT ignored.
    let (said, out) = launch_through_the_starts_wait(&world, |pid| {
        let sent = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status();
        assert!(sent.expect("kill runs").success());
    });
    assert_eq!(out.status.code(), Some(143), "{said}");
    for line in [
        "t2 not launched: interrupted; no session was started",
        "next: greenlift programme launch p t2",
        "or give the ticket back: greenlift programme release p t2",
    ] {
        assert!(said.contains(line), "{said}");
    }
    assert_eq!(world.holds(DRIVER)["programme"]["ticket"], "t2");
    assert!(!world.fake_ran(), "nothing may start");
}

#[test]
fn a_pause_set_during_the_wait_for_the_starts_lock_starts_nothing() {
    let world = World::new("hand-paused-waiting");
    world.claim("t2", DRIVER);
    let (said, out) =
        launch_through_the_starts_wait(&world, |_| world.front_matter(PAUSED_UNTIL_2999));
    assert_eq!(out.status.code(), Some(8), "{said}");
    assert!(said.contains("released the claim of sess-driver"), "{said}");
    assert_eq!(world.launch_files(), 0);
    assert!(!world.fake_ran(), "nothing may start");
}

/// A `sleep` of the test's own, killed when the test ends, however it ends.
struct Sleeper(std::process::Child);

impl Sleeper {
    fn start() -> Self {
        Self(
            std::process::Command::new("sleep")
                .arg("300")
                .spawn()
                .expect("sleep"),
        )
    }
}

impl Drop for Sleeper {
    fn drop(&mut self) {
        let _ = self.0.kill(); // the test's own sleep
        let _ = self.0.wait(); // reaping only
    }
}

#[test]
fn a_running_session_with_no_claim_fills_the_host() {
    use greenlift_programme::programme::launch::record;
    let world = World::new("hand-unclaimed");
    world.claim("t2", DRIVER);
    let child = Sleeper::start();
    let launches = record::launches_dir(&world.state);
    let session = "0a1b2c3d-0000-4000-8000-00000000beef";
    let now = chrono::Utc::now().timestamp();
    record::write(
        &launches,
        &record::LaunchRecord {
            version: record::RECORD_VERSION,
            repo: "elsewhere".into(),
            repo_key: "elsewhere".into(),
            slug: "q".into(),
            ticket: "t9".into(),
            session: session.into(),
            driver: "d".into(),
            pid: Some(child.0.id()),
            started: None,
            launcher_pid: None,
            launched_at: now,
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
    let out = world
        .launch_by_hand(&["--detach"])
        .envs([
            ("GREENGATE_HOST_SLOTS", "1"),
            ("GREENLIFT_DRIVE_SESSION_HEADROOM", "0"),
        ])
        .output()
        .expect("greenlift runs");
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{stderr}");
    assert!(
        stderr.contains("host full (1 of 1); see greenlift programme watch --all"),
        "{stderr}"
    );
    assert!(!world.fake_ran(), "nothing may start");
}

/// `alpha` gets an origin, a worktree on the ticket's branch at the old tip,
/// and a commit a peer pushed on top. Returns the worktree, the old tip and
/// the pushed one.
fn taken_over(world: &World) -> (PathBuf, String, String) {
    let rev = |dir: &Path, name: &str| {
        let out = git_command(dir)
            .args(["rev-parse", name])
            .output()
            .expect("git runs");
        text(&out.stdout).trim().to_string()
    };
    let repo = world.repo();
    let tree = world.root.join("tree");
    let peer = world.root.join("peer");
    git(&world.root, &["init", "-q", "--bare", "origin.git"]);
    git(&repo, &["remote", "add", "origin", "../origin.git"]);
    let path = tree.to_str().expect("utf8");
    git(&repo, &["worktree", "add", "-q", "-b", "prog/p/t2", path]);
    git(&repo, &["push", "-q", "origin", "HEAD", "prog/p/t2"]);
    git(&world.root, &["clone", "-q", "origin.git", "peer"]);
    git(&peer, &["checkout", "-q", "prog/p/t2"]);
    git(&peer, &["commit", "-q", "--allow-empty", "-m", "peer"]);
    git(&peer, &["push", "-q", "origin", "prog/p/t2"]);
    let (old, pushed) = (rev(&tree, "HEAD"), rev(&peer, "HEAD"));
    (tree, old, pushed)
}

fn tip_of(world: &World, name: &str) -> String {
    let out = git_command(&world.repo())
        .args(["rev-parse", name])
        .output()
        .expect("git runs");
    text(&out.stdout).trim().to_string()
}

#[test]
fn a_launch_over_a_behind_worktree_leaves_it_at_origins_tip() {
    let world = World::new("catchup-ff");
    let (_tree, _old, pushed) = taken_over(&world);
    world.claim("t2", DRIVER);
    world.result("DONE x", false);
    let out = world.launch(&["--json"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(tip_of(&world, "prog/p/t2"), pushed);
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("greenlift: catch-up: alpha: fast-forwarded"),
        "{stderr}"
    );
    serde_json::from_slice::<Value>(&out.stdout).expect("stdout is one JSON line");
}

#[test]
fn a_launch_over_a_dirty_behind_worktree_sets_it_aside_and_says_so() {
    let world = World::new("catchup-aside");
    let (tree, old, pushed) = taken_over(&world);
    std::fs::write(tree.join("unsaved"), "work").expect("unsaved");
    world.claim("t2", DRIVER);
    world.result("DONE x", false);
    let out = world.launch(&[], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let kept = format!("refs/set-aside/p/t2/{}", &old[..12]);
    assert_eq!(tip_of(&world, "prog/p/t2"), pushed);
    assert_eq!(tip_of(&world, &kept), old);
    assert!(tree.join("unsaved").exists());
    let stderr = text(&out.stderr);
    let line = stderr
        .lines()
        .find(|line| line.starts_with("greenlift: catch-up: alpha: set aside"))
        .unwrap_or_else(|| panic!("{stderr}"));
    assert!(line.contains(&kept), "{line}");
    let brief = &world.argv()[1];
    assert!(brief.contains(line), "{brief}");

    // A later launch's brief still lists the ref.
    world.claim("t2", DRIVER);
    let again = world.launch(&[], &[]);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
    let brief = &world.argv()[1];
    assert!(brief.contains(&format!("is kept in {kept}")), "{brief}");
}

/// A Ctrl-C while origin is being read: nothing is written, the claim is
/// released and no session starts.
#[test]
fn a_signal_while_catching_up_releases_the_claim_and_starts_nothing() {
    let world = World::new("catchup-signal");
    let (_tree, old, _pushed) = taken_over(&world);
    git(
        &world.repo(),
        &[
            "remote",
            "set-url",
            "origin",
            "git@unreachable.invalid:x.git",
        ],
    );
    let asked = world.root.join("ssh-asked");
    let ssh = world.root.join("ownerbin/ssh");
    std::fs::write(
        &ssh,
        format!("#!/bin/sh\ntouch '{}'\nexec sleep 30\n", asked.display()),
    )
    .expect("fake ssh");
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    world.claim("t2", DRIVER);
    let args = world.launch_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let child = world
        .command(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("greenlift runs");
    assert!(
        greenlift_core::test_support::wait_until(Duration::from_secs(20), || asked.exists()),
        "origin was not asked"
    );
    let signalled = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("kill runs");
    assert!(signalled.success());
    let out = child.wait_with_output().expect("greenlift ends");
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(130), "{stderr}");
    assert!(stderr.contains("not launched: interrupted"), "{stderr}");
    assert!(!world.fake_ran(), "{stderr}");
    assert_eq!(world.holds(DRIVER)["programme"], Value::Null);
    assert_eq!(tip_of(&world, "prog/p/t2"), old);
}

/// A git hook that holds its command until [`Hold::let_go`], 30 s at most.
struct Hold {
    held: PathBuf,
    go: PathBuf,
    ended: PathBuf,
}

impl Hold {
    fn in_hook(world: &World, name: &str) -> Self {
        let hold = Self {
            held: world.root.join("held"),
            go: world.root.join("go"),
            ended: world.root.join("hook-ended"),
        };
        let hooks = world.repo().join(".git/hooks");
        std::fs::create_dir_all(&hooks).expect("hooks");
        // The repository's own default, whatever the host's global config says.
        git(
            &world.repo(),
            &["config", "core.hooksPath", hooks.to_str().expect("utf8")],
        );
        let hook = hooks.join(name);
        std::fs::write(
            &hook,
            format!(
                "#!/bin/sh\ntouch '{}'\nn=0\nwhile [ ! -e '{}' ] && [ \"$n\" -lt 600 ]; do sleep 0.05; n=$((n+1)); done\ntouch '{}'\n",
                hold.held.display(),
                hold.go.display(),
                hold.ended.display()
            ),
        )
        .expect("hook");
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        hold
    }

    fn wait_held(&self) {
        assert!(
            greenlift_core::test_support::wait_until(Duration::from_secs(20), || self
                .held
                .exists()),
            "the step was never held"
        );
    }

    fn still_holds(&self) -> bool {
        !self.ended.exists()
    }

    fn let_go(&self) {
        std::fs::write(&self.go, "").expect("go");
    }
}

/// A launch under way, its stderr read line by line.
struct Launching {
    child: std::process::Child,
    stderr: Option<std::io::BufReader<std::process::ChildStderr>>,
    said: String,
}

impl Launching {
    fn start(world: &World, env: &[(&str, &str)]) -> Self {
        let args = world.launch_args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut child = world
            .command(&args)
            .envs(env.iter().copied())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("greenlift runs");
        let stderr = child.stderr.take().map(std::io::BufReader::new);
        Self {
            child,
            stderr,
            said: String::new(),
        }
    }

    /// SIGTERM: a background run inherits SIGINT ignored.
    fn terminate(&self) {
        let sent = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status();
        assert!(sent.expect("kill runs").success());
    }

    fn read_until(&mut self, expected: &str) {
        let stderr = self.stderr.as_mut().expect("stderr is read");
        while !self.said.contains(expected) {
            let read = std::io::BufRead::read_line(stderr, &mut self.said).expect("stderr");
            assert!(read > 0, "never said {expected:?}: {}", self.said);
        }
    }

    fn read_hint(&mut self) {
        self.read_until(
            "greenlift: catch-up: stopping after this step, then releasing any claim taken\n",
        );
        self.read_until(
            "greenlift: catch-up: another Ctrl-C is not needed (60 s limit per git command)\n",
        );
    }

    fn runs_for(&mut self, time: Duration) -> bool {
        !greenlift_core::test_support::wait_until(time, || {
            self.child.try_wait().expect("try_wait").is_some()
        })
    }

    /// Its exit code and everything it said.
    fn end(mut self) -> (Option<i32>, String) {
        if let Some(mut stderr) = self.stderr.take() {
            std::io::Read::read_to_string(&mut stderr, &mut self.said).expect("stderr");
        }
        let status = self.child.wait().expect("greenlift ends");
        (status.code(), std::mem::take(&mut self.said))
    }
}

impl Drop for Launching {
    /// A failed assertion must not leave the launch running.
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill(); // it may have ended since try_wait
            let _ = self.child.wait(); // best effort: the test already failed
        }
    }
}

/// No claim on the ticket, no launch record and no session.
fn assert_nothing_left(world: &World) {
    assert_eq!(world.launch_files(), 0);
    assert!(!world.fake_ran(), "nothing may start");
    // Refused while anyone holds the ticket.
    world.claim("t2", "sess-next");
}

/// A launch held in the fast-forward of a behind worktree.
fn held_fast_forward(tag: &str) -> (World, Hold, Launching) {
    held_fast_forward_with(tag, &[])
}

/// [`held_fast_forward`] with `env` set on the launch.
fn held_fast_forward_with(tag: &str, env: &[(&str, &str)]) -> (World, Hold, Launching) {
    let world = World::new(tag);
    taken_over(&world);
    world.claim("t2", DRIVER);
    let hold = Hold::in_hook(&world, "post-merge");
    let launching = Launching::start(&world, env);
    hold.wait_held();
    (world, hold, launching)
}

#[test]
fn a_signal_in_a_held_local_step_is_said_at_once_and_releases_the_claim() {
    let (world, hold, mut launching) = held_fast_forward("sig-step");
    launching.terminate();
    launching.read_hint();
    assert!(hold.still_holds(), "said only after the step");
    hold.let_go();
    let (code, said) = launching.end();
    assert_eq!(code, Some(143), "{said}");
    assert!(
        said.contains("t2 not launched: interrupted; no session was started; claim released"),
        "{said}"
    );
    assert!(!said.contains("could not read the plans"), "{said}");
    assert_nothing_left(&world);
}

/// The claim store's lock, held by the test: no claim can be released.
fn claim_lock(world: &World) -> greenlift_core::procs::LockFile {
    let lock = find_lock(&world.state.join("claims")).expect("a programme lock file");
    greenlift_core::procs::LockFile::try_acquire(&lock)
        .expect("lock opens")
        .expect("lock is free")
}

/// The session the one launch record left names.
fn the_kept_record(world: &World) -> String {
    let records = launch_records(world);
    assert_eq!(records.len(), 1, "{records:?}");
    let session = records[0]["session"].as_str().expect("session");
    assert_ne!(session, DRIVER);
    session.to_string()
}

fn release_line(world: &World, session: &str) -> String {
    format!(
        "next: greenlift programme release p t2 --dir {} --session {session}",
        world.repo().display()
    )
}

#[test]
fn a_failed_release_at_a_signal_keeps_the_record() {
    // No launcher of the environment: the record is of a session of this
    // host, which a drive pass can read as ended.
    let (world, hold, mut launching) =
        held_fast_forward_with("sig-locked", &[("GREENLIFT_LAUNCHER", "")]);
    let held = claim_lock(&world);
    launching.terminate();
    launching.read_hint();
    hold.let_go();
    let (code, said) = launching.end();
    drop(held);
    assert_eq!(code, Some(143), "{said}");
    let session = the_kept_record(&world);
    assert!(
        said.contains(&format!(
            "greenlift: warning: could not release the claim of {session}: "
        )),
        "{said}"
    );
    assert!(
        said.contains(&format!(
            "t2 not launched: interrupted; no session was started; the release of the claim of {session} could not be confirmed; its launch record is kept for the next drive pass\n"
        )),
        "{said}"
    );
    assert!(said.contains(&release_line(&world, &session)), "{said}");
    assert_eq!(world.holds(&session)["programme"]["ticket"], "t2");
    let (row, plain) = launches_row(&world);
    assert_eq!(row["session"], session.as_str(), "{row} {plain}");

    // A hand drive runs an approved map once it is on origin, and not under
    // the tick's mark.
    world.front_matter(APPROVED);
    let repo = world.repo();
    git(&repo, &["commit", "-q", "-am", "approve"]);
    git(&repo, &["push", "-q", "origin", "HEAD"]);
    let drive = world
        .command(&["drive", "p", "--dir", repo.to_str().expect("utf8")])
        .env_remove("GREENLIFT_DRIVE_PASS")
        .output()
        .expect("greenlift runs");
    assert_eq!(
        world.holds(&session)["programme"],
        Value::Null,
        "{}{}",
        text(&drive.stdout),
        text(&drive.stderr)
    );
}

#[test]
fn a_failed_release_at_a_failed_spawn_keeps_the_record() {
    let missing = "/nonexistent/no-such-claude";
    let (world, hold, launching) =
        held_fast_forward_with("spawn-locked", &[("GREENLIFT_LAUNCHER", missing)]);
    let held = claim_lock(&world);
    hold.let_go();
    let (code, said) = launching.end();
    drop(held);
    assert_eq!(code, Some(1), "{said}");
    let session = the_kept_record(&world);
    assert!(said.contains("could not start "), "{said}");
    assert!(
        said.contains(&format!(
            "; the release of the claim of {session} could not be confirmed; its launch record is kept for the next drive pass\n"
        )),
        "{said}"
    );
    assert!(!said.contains("the claim was released"), "{said}");
    assert!(
        said.contains(&format!(
            "{} && greenlift programme claim p t2",
            release_line(&world, &session)
        )),
        "{said}"
    );
    assert_eq!(world.holds(&session)["programme"]["ticket"], "t2");
}

#[test]
fn a_release_lock_timeout_keeps_the_session_in_its_retry() {
    let world = World::new("release-locked");
    world.claim("t2", DRIVER);
    let _held = claim_lock(&world);
    let repo = world.repo();
    let out = world.run(&[
        "release",
        "p",
        "t2",
        "--dir",
        repo.to_str().expect("utf8"),
        "--session",
        DRIVER,
    ]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    let next = stderr
        .lines()
        .find(|line| line.starts_with("next: "))
        .expect("a next line");
    assert!(next.ends_with(&format!(" --session {DRIVER}")), "{stderr}");
}

#[test]
fn a_repeated_signal_neither_kills_the_launch_nor_keeps_the_claim() {
    let (world, hold, mut launching) = held_fast_forward("sig-twice");
    launching.terminate();
    launching.read_hint();
    launching.terminate();
    assert!(launching.runs_for(Duration::from_secs(1)), "it was killed");
    hold.let_go();
    let (code, said) = launching.end();
    assert_eq!(code, Some(143), "{said}");
    assert_nothing_left(&world);
}

#[test]
fn a_signal_while_greenbelay_is_asked_is_said_and_releases_the_claim() {
    let world = World::new("sig-owner");
    let (_tree, old, _pushed) = taken_over(&world);
    world.claim("t2", DRIVER);
    let mut launching = Launching::start(
        &world,
        &[
            ("CLAUDE_CODE_SESSION_ID", DRIVER),
            ("FAKE_OWNER_SLEEP", "30"),
        ],
    );
    let pid_file = PathBuf::from(format!("{}.pid", world.owner_log().display()));
    let mut pid = String::new();
    assert!(
        greenlift_core::test_support::wait_until(Duration::from_secs(20), || {
            pid = std::fs::read_to_string(&pid_file).unwrap_or_default();
            pid.ends_with('\n')
        }),
        "greenbelay was never asked"
    );
    launching.terminate();
    launching.read_hint();
    let held = Command::new("kill").args(["-0", pid.trim()]).status();
    assert!(held.expect("kill runs").success(), "said only after it");
    let (code, said) = launching.end();
    assert_eq!(code, Some(143), "{said}");
    assert_eq!(tip_of(&world, "prog/p/t2"), old);
    assert_nothing_left(&world);
}

#[test]
fn a_release_after_a_signal_waits_for_a_busy_claim_lock() {
    use greenlift_programme::programme::claim;
    let (world, hold, mut launching) = held_fast_forward("sig-busy");
    launching.terminate();
    launching.read_hint();

    let gate = greenlift_programme::programme::gitgate::Gate::new(1);
    let common = greenlift_programme::programme::load::git_common_dir(&gate, &world.repo());
    let key = claim::ClaimKey {
        repo_key: claim::repo_key(&common.expect("common dir")),
        slug: "p".into(),
    };
    let store = claim::Store::in_state_dir(&world.state);
    let (locked, is_locked) = std::sync::mpsc::channel();
    let (let_go, asked) = std::sync::mpsc::channel::<()>();
    let writers = std::thread::spawn(move || {
        let now = chrono::Utc::now().timestamp();
        let lock = store.lock(&key, claim::LOCK_WAIT, now).expect("lock");
        // Claims keep being written, so the lock reads as busy, not stuck.
        loop {
            lock.claim_work("t1", "writer", "/r", claim::Contest::Refuse, now)
                .expect("claim");
            let _ = locked.send(()); // only the first is waited for
            if asked.recv_timeout(Duration::from_millis(50))
                != Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            {
                return;
            }
        }
    });
    is_locked.recv().expect("the writers hold the lock");
    hold.let_go();
    // Said once the release has waited past the point a signal used to end it.
    launching.read_until("waiting for the claim lock");
    drop(let_go);
    writers.join().expect("writers");
    let (code, said) = launching.end();
    assert_eq!(code, Some(143), "{said}");
    assert_nothing_left(&world);
}

#[test]
fn a_signal_with_stderr_closed_still_releases_the_claim() {
    let world = World::new("sig-closed");
    taken_over(&world);
    world.claim("t2", DRIVER);
    let hold = Hold::in_hook(&world, "post-merge");
    // greenbelay refuses, so its warning is written while the claim is held.
    let mut launching = Launching::start(
        &world,
        &[("CLAUDE_CODE_SESSION_ID", DRIVER), ("FAKE_OWNER_EXIT", "3")],
    );
    launching.stderr = None;
    hold.wait_held();
    assert_eq!(world.owner_calls().len(), 1);
    launching.terminate();
    hold.let_go();
    let (code, _) = launching.end();
    assert_eq!(code, Some(143));
    assert_nothing_left(&world);
}

#[test]
fn a_signal_in_a_held_set_aside_detach_lets_the_set_aside_finish() {
    let world = World::new("sig-aside");
    let (tree, old, pushed) = taken_over(&world);
    std::fs::write(tree.join("unsaved"), "work").expect("unsaved");
    world.claim("t2", DRIVER);
    let hold = Hold::in_hook(&world, "post-checkout");
    let mut launching = Launching::start(&world, &[]);
    hold.wait_held();
    launching.terminate();
    launching.read_hint();
    hold.let_go();
    let (code, said) = launching.end();
    assert_eq!(code, Some(143), "{said}");
    let kept = format!("refs/set-aside/p/t2/{}", &old[..12]);
    assert_eq!(tip_of(&world, "prog/p/t2"), pushed, "{said}");
    assert_eq!(tip_of(&world, &kept), old);
    assert!(tree.join("unsaved").exists());
    let line = said
        .lines()
        .find(|line| line.starts_with("greenlift: catch-up: alpha: set aside"))
        .unwrap_or_else(|| panic!("{said}"));
    assert!(line.contains(&kept), "{line}");
    assert!(line.contains("left detached with its files"), "{line}");
    assert_nothing_left(&world);
}

/// The signal may land before the session is recorded or after: the claim is
/// the session's either way.
#[test]
fn a_signal_while_the_session_starts_leaves_it_the_claim() {
    let world = World::new("sig-start");
    world.claim("t2", DRIVER);
    let launching = Launching::start(&world, &[("FAKE_SLEEP", "3")]);
    assert!(
        greenlift_core::test_support::wait_until(Duration::from_secs(20), || world
            .out
            .join("env")
            .exists()),
        "the session never started"
    );
    launching.terminate();
    let (code, said) = launching.end();
    // None: it came once the usual effect was back.
    assert!(matches!(code, Some(143) | None), "{code:?} {said}");
    let session = session_of(&world.argv());
    assert_eq!(world.holds(&session)["programme"]["ticket"], "t2");
}

// --- A closed stderr cannot panic a launch's claim hand-over or release ---

impl World {
    /// A launch whose stderr has no reader, so every write to it fails.
    fn launch_closed(&self, extra: &[&str]) -> Output {
        let mut args = self.launch_args();
        args.extend(extra.iter().map(|s| (*s).to_string()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        closed(self.command(&args))
    }

    /// That the driver no longer holds any ticket.
    fn assert_driver_released(&self) {
        let held = self.holds(DRIVER);
        assert!(held["programme"].is_null(), "{held}");
    }
}

#[test]
fn a_paused_map_with_stderr_closed_releases_the_claim() {
    let world = World::new("closed-paused");
    world.front_matter(APPROVED);
    world.claim("t2", DRIVER);
    world.front_matter(PAUSED_UNTIL_2999);
    let out = world.launch_closed(&[]);
    assert_eq!(out.status.code(), Some(8));
    assert!(!world.fake_ran());
    world.assert_driver_released();
}

#[test]
fn an_unmet_wait_with_stderr_closed_releases_the_claim() {
    let world = World::new("closed-waits");
    world.claim("t2", DRIVER);
    let waiting = ticket("open", "", "Second").replace(
        "blocked_by = []\n",
        "blocked_by = []\nwaits_on = [\"github-release:o/r~2.0\"]\n",
    );
    std::fs::write(world.repo().join("docs/programmes/p/t2.md"), waiting).expect("ticket");
    let out = world.launch_closed(&[]);
    assert_eq!(out.status.code(), Some(8));
    assert!(!world.fake_ran());
    world.assert_driver_released();
}

#[test]
fn a_bounced_ticket_with_stderr_closed_releases_the_claim() {
    use greenlift_programme::programme::{claim, drive, gitgate, load};

    let world = World::new("closed-bounced");
    world.claim("t2", DRIVER);
    let gate = gitgate::Gate::for_open_files();
    let common = load::git_common_dir(&gate, &world.repo()).expect("common dir");
    let dir = drive::programme_dir(&world.state, &claim::repo_key(&common), "p");
    std::fs::create_dir_all(&dir).expect("drive dir");
    let records: Vec<Value> = ["a", "b", "c"]
        .iter()
        .map(|event| {
            serde_json::json!({"event": event, "reason": "HELD needs sudo",
                "own": true, "at": 1000, "counts": true})
        })
        .collect();
    let store = serde_json::json!({"events": {}, "holds": {"t2": {"records": records}}});
    std::fs::write(dir.join("events.json"), store.to_string()).expect("seed");

    let out = world.launch_closed(&[]);
    assert_eq!(out.status.code(), Some(8));
    let facts: Value = serde_json::from_slice(&out.stdout).expect("one JSON line");
    assert_eq!(facts["stopped"], "bounced");
    assert!(!world.fake_ran());
    world.assert_driver_released();
}

#[test]
fn a_paused_map_with_no_shared_state_and_stderr_closed_releases_the_claim() {
    let world = World::new("closed-no-state");
    world.front_matter(APPROVED);
    world.claim("t2", DRIVER);
    world.front_matter(PAUSED_UNTIL_2999);
    let config = world.root.join("config");
    std::fs::create_dir_all(&config).expect("config");
    let machine = config.join("machine.toml");
    std::fs::write(
        &machine,
        "schema_version = 1\nshared_state = \"external\"\n",
    )
    .expect("machine");

    // With stderr open this launch warns that it has no shared state.
    let open = world.launch(&[], &[]);
    assert_eq!(open.status.code(), Some(8));
    let said = text(&open.stderr);
    assert!(said.contains("it ends by itself"), "{said}");
    std::fs::remove_file(&machine).expect("machine removed");
    world.front_matter(APPROVED);
    world.claim("t2", DRIVER);
    world.front_matter(PAUSED_UNTIL_2999);
    std::fs::write(
        &machine,
        "schema_version = 1\nshared_state = \"external\"\n",
    )
    .expect("machine");

    let out = world.launch_closed(&[]);
    assert_eq!(out.status.code(), Some(8));
    std::fs::remove_file(&machine).expect("machine removed");
    world.assert_driver_released();
}

#[test]
fn a_detached_launch_with_stderr_closed_keeps_the_new_sessions_claim() {
    let world = World::new("closed-detach");
    world.claim("t2", DRIVER);
    let charged = ticket("open", "", "Second").replace(
        "blocked_by = []\n",
        "blocked_by = []\nrepos = [\"alpha\"]\n",
    );
    std::fs::write(world.repo().join("docs/programmes/p/t2.md"), charged).expect("ticket");
    // A store that does not parse is warned about under the confirmed claim.
    let orchestrator = world.state.join("orchestrator");
    std::fs::create_dir_all(&orchestrator).expect("orchestrator");
    std::fs::write(orchestrator.join("footprints.json"), "{").expect("footprints");
    world.result("DONE https://example.com/pull/7", false);

    let out = world.launch_closed(&["--detach"]);
    assert_eq!(out.status.code(), Some(0));
    let stdout = text(&out.stdout);
    let session = stdout
        .strip_prefix("started ")
        .and_then(|rest| rest.split(' ').next())
        .unwrap_or_else(|| panic!("{stdout}"));
    let deadline = Instant::now() + Duration::from_secs(60);
    while !world.out.join("done").exists() {
        assert!(Instant::now() < deadline, "the session never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(world.holds(session)["programme"]["ticket"], "t2");
    world.assert_driver_released();
}

#[test]
fn a_launch_with_no_report_and_stderr_closed_leaves_no_claim() {
    let world = World::new("closed-noreport");
    world.claim("t2", DRIVER);
    world.result("I did things", false);
    let out = world.launch_closed(&[]);
    assert_eq!(out.status.code(), Some(4));
    let session = session_of(&world.argv());
    assert_eq!(world.holds(&session)["programme"], Value::Null);
    world.assert_driver_released();
}

/// Runs `command` with a stderr that has no reader, so every write to it
/// fails.
fn closed(mut command: Command) -> Output {
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    command
        .stdout(Stdio::piped())
        .stderr(writer)
        .spawn()
        .expect("greenlift runs")
        .wait_with_output()
        .expect("greenlift ends")
}

impl World {
    /// `verb p t2 --dir <repo> --session <session>`.
    fn on_t2(&self, verb: &str, session: &str) -> Command {
        let repo = self.repo();
        self.command(&[
            verb,
            "p",
            "t2",
            "--dir",
            repo.to_str().expect("utf8"),
            "--session",
            session,
        ])
    }

    /// A detached launch of t2 whose session has reported and ended, its
    /// claim still held: the session id.
    fn ended_with_a_leftover_claim(&self) -> String {
        self.claim("t2", DRIVER);
        self.result("DONE https://example.com/pull/7", false);
        let out = self.launch(&["--detach"], &[]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let session = session_of_started(&out);
        let exit = self.exit_file(&session);
        assert!(
            greenlift_core::test_support::wait_until(Duration::from_secs(60), || {
                std::fs::read_to_string(&exit).is_ok_and(|status| !status.trim().is_empty())
            }),
            "no exit status"
        );
        assert_eq!(self.holds(&session)["programme"]["ticket"], "t2");
        session
    }

    fn exit_file(&self, session: &str) -> PathBuf {
        self.state.join("launches").join(format!("{session}.exit"))
    }

    /// `programme wait p t2`.
    fn wait_t2(&self) -> Command {
        let repo = self.repo();
        self.command(&["wait", "p", "t2", "--dir", repo.to_str().expect("utf8")])
    }
}

/// The session id of a detached launch's `started <id> ...` line.
fn session_of_started(out: &Output) -> String {
    let stdout = text(&out.stdout);
    stdout
        .strip_prefix("started ")
        .and_then(|rest| rest.split(' ').next())
        .unwrap_or_else(|| panic!("{stdout}"))
        .to_string()
}

#[test]
fn a_host_place_warning_with_stderr_closed_still_starts_the_session() {
    let started = |tag: &str| {
        let world = World::new(tag);
        world.claim("t2", DRIVER);
        world.result("DONE https://example.com/pull/7", false);
        let mut command = world.launch_by_hand(&["--detach"]);
        command.env("GREENLIFT_DRIVE_SESSION_HEADROOM", "many");
        (world, command)
    };
    let (_open_world, mut command) = started("open-place");
    let open = command.output().expect("greenlift runs");
    let said = text(&open.stderr);
    assert!(said.contains("GREENLIFT_DRIVE_SESSION_HEADROOM"), "{said}");
    assert_eq!(open.status.code(), Some(0), "{said}");

    let (world, command) = started("closed-place");
    let out = closed(command);
    assert_eq!(out.status.code(), open.status.code());
    let session = session_of_started(&out);
    assert!(
        greenlift_core::test_support::wait_until(Duration::from_secs(60), || world
            .out
            .join("done")
            .exists()),
        "the session never ended"
    );
    assert_eq!(world.holds(&session)["programme"]["ticket"], "t2");
    world.assert_driver_released();
}

#[test]
fn a_claim_with_stderr_closed_is_held() {
    let open_world = World::new("open-claim");
    let open = open_world
        .on_t2("claim", "sess-a")
        .output()
        .expect("greenlift runs");
    assert_eq!(open.status.code(), Some(0), "{}", text(&open.stderr));
    assert!(!open.stderr.is_empty());

    let world = World::new("closed-claim");
    let out = closed(world.on_t2("claim", "sess-a"));
    assert_eq!(out.status.code(), open.status.code());
    assert_eq!(world.holds("sess-a")["programme"]["ticket"], "t2");
}

#[test]
fn a_release_by_the_holder_with_stderr_closed_releases_the_claim() {
    let open_world = World::new("open-release");
    open_world.claim("t2", "sess-a");
    let open = open_world
        .on_t2("release", "sess-a")
        .output()
        .expect("greenlift runs");
    assert_eq!(open.status.code(), Some(0), "{}", text(&open.stderr));
    assert!(!open.stderr.is_empty());

    let world = World::new("closed-release");
    world.claim("t2", "sess-a");
    let out = closed(world.on_t2("release", "sess-a"));
    assert_eq!(out.status.code(), open.status.code());
    let held = world.holds("sess-a");
    assert!(held["programme"].is_null(), "{held}");
}

#[test]
fn a_release_by_another_session_with_stderr_closed_keeps_the_claim() {
    let world = World::new("closed-release-other");
    world.claim("t2", "sess-a");
    let open = world
        .on_t2("release", "sess-b")
        .output()
        .expect("greenlift runs");
    assert!(!open.stderr.is_empty());

    let out = closed(world.on_t2("release", "sess-b"));
    assert_eq!(out.status.code(), open.status.code());
    assert_eq!(world.holds("sess-a")["programme"]["ticket"], "t2");
}

#[test]
fn a_wait_past_a_bad_record_with_stderr_closed_releases_the_leftover_claim() {
    let ended = |tag: &str| {
        let world = World::new(tag);
        let session = world.ended_with_a_leftover_claim();
        std::fs::write(world.state.join("launches/bad.launch.json"), "{").expect("record");
        (world, session)
    };
    let (open_world, _) = ended("open-wait-skip");
    let open = open_world.wait_t2().output().expect("greenlift runs");
    let said = text(&open.stderr);
    assert!(said.contains("skipped launch record"), "{said}");
    assert!(said.contains("released leftover claim"), "{said}");

    let (world, session) = ended("closed-wait-skip");
    let out = closed(world.wait_t2());
    assert_eq!(out.status.code(), open.status.code());
    let held = world.holds(&session);
    assert!(held["programme"].is_null(), "{held}");
}

#[test]
fn a_wait_with_no_exit_status_and_stderr_closed_releases_the_claim() {
    let ended = |tag: &str| {
        let world = World::new(tag);
        let session = world.ended_with_a_leftover_claim();
        // The detaching shell's file with no status in it: it ended without one.
        std::fs::write(world.exit_file(&session), "").expect("exit file");
        (world, session)
    };
    let (open_world, _) = ended("open-wait-noexit");
    let open = open_world.wait_t2().output().expect("greenlift runs");
    let said = text(&open.stderr);
    assert!(said.contains("its report is unchecked"), "{said}");

    let (world, session) = ended("closed-wait-noexit");
    let out = closed(world.wait_t2());
    assert_eq!(out.status.code(), open.status.code());
    let held = world.holds(&session);
    assert!(held["programme"].is_null(), "{held}");
}

#[test]
fn a_refused_relaunch_with_stderr_closed_keeps_the_holders_claim() {
    let refused = |tag: &str| {
        let world = World::new(tag);
        world.claim("t2", "sess-a");
        let full = world.fill_the_host();
        let mut command = world.on_t2("relaunch", "sess-a");
        command.envs(full);
        (world, command)
    };
    let (_open_world, mut command) = refused("open-relaunch");
    let open = command.output().expect("greenlift runs");
    let said = text(&open.stderr);
    assert!(said.contains("host full"), "{said}");

    let (world, command) = refused("closed-relaunch");
    let out = closed(command);
    assert_eq!(out.status.code(), open.status.code());
    assert_eq!(world.holds("sess-a")["programme"]["ticket"], "t2");
    assert!(!world.fake_ran());
}
