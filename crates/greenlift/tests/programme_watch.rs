//! `greenlift programme watch` (drive-only t20): which claim sessions of a
//! programme are alive, through the real binary on a fixture repository,
//! with a scratch `GREENLIFT_STATE_DIR` and a scratch `CLAUDE_CONFIG_DIR`
//! holding the host registry (`sessions/<pid>.json`) and transcripts.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};
use greenlift_programme::programme::claim::repo_key;
use greenlift_programme::programme::launch::record;
use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "# Demo\n\n## Destination\n\nShip it.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\nNone.\n\n## Not yet specified\n\nNone.\n\n## Out of scope\n\nNone.\n";

const TICKET: &str = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = []\n+++\n# Second\n\n## Question\n\nWhich?\n";

/// Another session, live in the registry, so it is never empty.
const OTHER: &str = "0f0f0f0f-1111-4222-8333-444455556666";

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

/// A pattern only the `pgrep` that test process `pid` runs has in its
/// arguments. nextest runs each test in its own process, so a pattern they
/// shared would make two probes find each other. The closing word keeps pid
/// 10 from matching pid 101. A `u64`, to hold a pid no host gives.
fn probe_pattern(pid: u64) -> String {
    format!("no-process-has-this-9f8e7d-{pid}-end")
}

/// What `pgrep -f` exits with for `pattern`: 0 a match, 1 none.
fn pgrep_code(pattern: &str) -> Result<Option<i32>, std::io::ErrorKind> {
    Command::new("pgrep")
        .args(["-f", "--", pattern])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.code())
        .map_err(|error| error.kind())
}

/// Fails the test when `pgrep` does not run here or does not answer 1 for no
/// match: every row would be `unknown`, and the test would check nothing.
/// Asked once: two threads asking at the same moment would find each
/// other's `pgrep`. Returns the pattern it asked for.
fn require_pgrep() -> &'static str {
    type Asked = (String, Result<Option<i32>, std::io::ErrorKind>);
    static ASKED: std::sync::OnceLock<Asked> = std::sync::OnceLock::new();
    let (pattern, answer) = ASKED.get_or_init(|| {
        let pattern = probe_pattern(std::process::id().into());
        let answer = pgrep_code(&pattern);
        (pattern, answer)
    });
    assert_eq!(
        *answer,
        Ok(Some(1)),
        "this test needs a working pgrep: `pgrep -f -- {pattern}` should exit 1, no match"
    );
    pattern
}

#[test]
fn a_probe_does_not_match_another_test_process() {
    // First, so that no other thread's probe of this pattern still runs.
    let ours = require_pgrep();
    let theirs = probe_pattern(u64::from(std::process::id()) * 1_000_000);
    let mut decoy = Command::new("sh")
        .args(["-c", "read _", "sh", &theirs])
        .stdin(Stdio::piped())
        .spawn()
        .expect("sh");
    let found = pgrep_code(&theirs);
    let matched = pgrep_code(ours);
    let _ = decoy.kill(); // the test's own shell
    let _ = decoy.wait(); // reaping only
    assert_eq!(found, Ok(Some(0)), "the decoy is alive and seen");
    assert_eq!(matched, Ok(Some(1)), "another process's probe is not ours");
}

struct World {
    _scratch: TempDir,
    root: PathBuf,
    state: PathBuf,
    config: PathBuf,
    /// This test's session id, from [`session_id`].
    session: String,
    children: Vec<Child>,
}

impl Drop for World {
    fn drop(&mut self) {
        for child in &mut self.children {
            let _ = child.kill(); // the test's own sleep
            let _ = child.wait(); // reaping only
        }
    }
}

impl World {
    fn new(tag: &str) -> Self {
        let scratch = short_temp_dir(&format!("watch-{tag}"));
        let root = scratch.to_path_buf();
        let state = root.join("state");
        let config = root.join("claude");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::create_dir_all(config.join("sessions")).expect("sessions");
        let repo = root.join("alpha");
        let dir = repo.join("docs/programmes/p");
        std::fs::create_dir_all(&dir).expect("programme dir");
        git(&repo, &["init", "-q"]);
        std::fs::write(dir.join("map.md"), MAP).expect("map");
        std::fs::write(dir.join("t2.md"), TICKET).expect("ticket");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut world = Self {
            _scratch: scratch,
            root,
            state,
            config,
            session: session_id(tag),
            children: Vec::new(),
        };
        let other = world.live_pid();
        world.register(other, OTHER);
        world
    }

    fn s(&self) -> &str {
        &self.session
    }

    fn repo(&self) -> String {
        self.root.join("alpha").to_str().expect("utf8").to_string()
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("greenlift runs")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_") || name.starts_with("CLAUDE") {
                command.env_remove(&key);
            }
        }
        command
            .env("GREENLIFT_STATE_DIR", &self.state)
            // A resume opens a viewer pane (t40): never in the host's herdr.
            .env("GREENLIFT_HERDR", "off")
            // The host's ANTHROPIC_API_KEY must not make the spend real.
            .env("GREENLIFT_ORCHESTRATOR_SPEND", "notional")
            .env("CLAUDE_CONFIG_DIR", &self.config)
            // The clear-relay logs (t21) are read under it: never the host's.
            .env("XDG_STATE_HOME", self.root.join("xdg"))
            .arg("programme")
            .args(args);
        command
    }

    /// This test's session claims t2, its claim then aged 10 minutes (past the hand-over
    /// grace).
    fn claim_aged(&self) {
        let repo = self.repo();
        let out = self.run(&[
            "claim",
            "p",
            "t2",
            "--dir",
            &repo,
            "--session",
            &self.session,
        ]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let path = self.claim_file().expect("claim file");
        let body = std::fs::read_to_string(&path).expect("claim");
        let ago = now() - 600;
        let aged: String = body
            .lines()
            .map(|line| {
                if line.starts_with("refreshed_at") {
                    format!("refreshed_at = {ago}")
                } else if line.starts_with("claimed_at") {
                    format!("claimed_at = {ago}")
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, aged).expect("age claim");
    }

    fn claim_file(&self) -> Option<PathBuf> {
        let claims = self.state.join("claims");
        for key in std::fs::read_dir(&claims).ok()?.flatten() {
            let path = key.path().join("p").join("t2.toml");
            if path.exists() {
                return Some(path);
            }
        }
        None
    }

    /// A live process of the test's own (a `sleep`), killed when the world
    /// drops.
    fn live_pid(&mut self) -> u32 {
        let child = Command::new("sleep").arg("300").spawn().expect("sleep");
        let pid = child.id();
        self.children.push(child);
        pid
    }

    /// A pid that ran and is gone: spawned, killed and reaped.
    fn gone_pid() -> u32 {
        let mut child = Command::new("sleep").arg("300").spawn().expect("sleep");
        let pid = child.id();
        child.kill().expect("kill");
        child.wait().expect("reap");
        pid
    }

    fn register(&self, pid: u32, session: &str) {
        let doc = serde_json::json!({"pid": pid, "sessionId": session, "peerProtocol": 1, "startedAt": 1});
        std::fs::write(
            self.config.join("sessions").join(format!("{pid}.json")),
            doc.to_string(),
        )
        .expect("register");
    }

    /// The session's transcript, last written `ago_secs` ago.
    fn transcript(&self, ago_secs: u64) {
        let dir = self.config.join("projects").join("-alpha");
        std::fs::create_dir_all(&dir).expect("projects");
        let path = dir.join(format!("{}.jsonl", self.session));
        std::fs::write(&path, "{}\n").expect("transcript");
        let at = SystemTime::now() - Duration::from_secs(ago_secs);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(at))
            .expect("mtime");
    }

    fn watch(&self, extra: &[&str]) -> (Output, Vec<Value>) {
        let repo = self.repo();
        let mut args = vec!["watch", "p", "--dir", &repo, "--json"];
        args.extend_from_slice(extra);
        let out = self.run(&args);
        let rows: Value = serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|_| panic!("json: {}{}", text(&out.stdout), text(&out.stderr)));
        (out, rows.as_array().expect("array").clone())
    }
}

fn now() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("clock")
            .as_secs(),
    )
    .expect("fits")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn row<'a>(rows: &'a [Value], session: &str) -> &'a Value {
    rows.iter()
        .find(|row| row["session"] == session)
        .unwrap_or_else(|| panic!("no row for {session} in {rows:?}"))
}

#[test]
fn a_killed_pid_is_dead_and_end_dead_frees_its_claim() {
    require_pgrep();
    let world = World::new("killed");
    world.claim_aged();
    world.register(World::gone_pid(), world.s());
    let (out, rows) = world.watch(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(rows.len(), 1, "{rows:?}");
    let dead = row(&rows, world.s());
    assert_eq!(dead["state"], "dead");
    assert_eq!(dead["role"], "driver");
    assert_eq!(dead["tickets"], serde_json::json!(["t2"]));
    assert!(dead["pid"].is_u64());
    assert!(world.claim_file().is_some(), "a listing frees nothing");

    let (out, rows) = world.watch(&["--end-dead"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(row(&rows, world.s())["state"], "dead");
    assert!(
        text(&out.stderr).contains(&format!("freed {}: 1 claims", world.s())),
        "{}",
        text(&out.stderr)
    );
    assert!(
        world.claim_file().is_none(),
        "the dead session's claim is freed"
    );
}

#[test]
fn a_transcript_older_than_30_min_is_silent() {
    require_pgrep();
    let mut world = World::new("silent");
    world.claim_aged();
    let pid = world.live_pid();
    world.register(pid, world.s());
    world.transcript(31 * 60 + 5);
    let (out, rows) = world.watch(&["--end-dead"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let silent = row(&rows, world.s());
    assert_eq!(silent["state"], "silent");
    assert_eq!(silent["silent_min"], 31);
    assert_eq!(silent["pid"], pid);
    assert!(
        !text(&out.stderr).contains("freed"),
        "{}",
        text(&out.stderr)
    );
    assert!(
        world.claim_file().is_some(),
        "a silent session keeps its claim"
    );
}

#[test]
fn a_clean_tombstone_is_ended_and_never_freed() {
    require_pgrep();
    let world = World::new("tombstone");
    world.claim_aged();
    let ended = world.state.join("claims").join("ended");
    std::fs::create_dir_all(&ended).expect("ended dir");
    std::fs::write(ended.join(world.s()), now().to_string()).expect("tombstone");
    let (out, rows) = world.watch(&["--end-dead"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(row(&rows, world.s())["state"], "ended");
    assert!(
        !text(&out.stderr).contains("freed"),
        "{}",
        text(&out.stderr)
    );
    assert!(
        world.claim_file().is_some(),
        "an ended session is never freed here"
    );
}

#[test]
fn a_hung_up_session_with_a_fresh_transcript_is_not_freed() {
    require_pgrep();
    // SIGHUP: the registry file went, the process may linger, and an
    // interactive session has no uuid in its argv.
    let world = World::new("hungup");
    world.claim_aged();
    world.transcript(60);
    let (out, rows) = world.watch(&["--end-dead"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let unknown = row(&rows, world.s());
    assert_eq!(unknown["state"], "unknown");
    assert_eq!(unknown["silent_min"], 1);
    assert!(unknown["pid"].is_null());
    assert!(world.claim_file().is_some());

    // The same with no transcript left: dead, and freed.
    std::fs::remove_dir_all(world.config.join("projects")).expect("rm transcript");
    let (_, rows) = world.watch(&["--end-dead"]);
    assert_eq!(row(&rows, world.s())["state"], "dead");
    assert!(world.claim_file().is_none());
}

#[test]
fn text_rows_and_an_empty_programme() {
    require_pgrep();
    let world = World::new("text");
    let repo = world.repo();
    let (out, rows) = world.watch(&[]);
    assert_eq!(out.status.code(), Some(0));
    assert!(rows.is_empty());
    let out = world.run(&["watch", "p", "--dir", &repo]);
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(text(&out.stderr).contains("no sessions hold a work claim in p"));

    world.claim_aged();
    world.register(World::gone_pid(), world.s());
    let out = world.run(&["watch", "p", "--dir", &repo]);
    assert_eq!(
        text(&out.stdout),
        format!("{}\tdriver\tdead\t-\tt2\t-\n", world.s())
    );
}

#[test]
fn a_busy_lock_marks_the_dead_session_ended_and_says_so() {
    require_pgrep();
    let world = World::new("busy");
    world.claim_aged();
    world.register(World::gone_pid(), world.s());
    let lock = world
        .claim_file()
        .expect("claim file")
        .with_file_name(".lock");
    let held = greenlift_core::procs::LockFile::try_acquire_private(&lock)
        .expect("lock opens")
        .expect("lock is free");
    let (out, _) = world.watch(&["--end-dead"]);
    drop(held);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains(&format!("lock busy: {} marked ended", world.s())),
        "{}",
        text(&out.stderr)
    );
    assert!(world
        .state
        .join("claims")
        .join("ended")
        .join(world.s())
        .exists());
    let (_, rows) = world.watch(&[]);
    assert_eq!(row(&rows, world.s())["state"], "ended");
}

#[test]
fn a_hung_pgrep_is_no_evidence() {
    require_pgrep();
    let world = World::new("hung");
    world.claim_aged();
    let bin = world.root.join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    let fake = bin.join("pgrep");
    std::fs::write(&fake, "#!/bin/sh\nexec sleep 10\n").expect("fake pgrep");
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("chmod");
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let repo = world.repo();
    let started = std::time::Instant::now();
    let out = world
        .command(&["watch", "p", "--dir", &repo, "--json", "--end-dead"])
        .env("PATH", path)
        .output()
        .expect("greenlift runs");
    assert!(
        started.elapsed() < Duration::from_secs(9),
        "pgrep was not cut off"
    );
    let rows: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(
        row(rows.as_array().expect("array"), world.s())["state"],
        "unknown"
    );
    assert!(world.claim_file().is_some(), "no evidence frees nothing");
}

/// A session id only this test has on the host. `pgrep` looks for it in
/// every process's arguments, so an id shared with another test, or with the
/// same test of a suite run beside this one, reads as a live session. The
/// tag comes first: messages shorten an id to its first group.
fn session_id(tag: &str) -> String {
    let hash = tag.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    }) & 0xffff_ffff_ffff;
    let pid = std::process::id();
    format!(
        "{:08x}-{:04x}-4687-9a1b-{pid:012x}",
        hash >> 16,
        hash & 0xffff
    )
}

// --- drive-only t22: `--all`, `--resume` and the action log ---

/// A fake `claude`: writes its working directory and argv to
/// `$FAKE_OUT/<pid>`, then sleeps `$FAKE_SLEEP` seconds when set, and
/// exits `$FAKE_EXIT` (0 when unset).
const FAKE_CLAUDE: &str = "#!/bin/sh\n\
    out=\"$FAKE_OUT/$$\"\n\
    { pwd -P; for a in \"$@\"; do printf '%s\\n' \"$a\"; done; } > \"$out.tmp\"\n\
    mv \"$out.tmp\" \"$out\"\n\
    [ -n \"$FAKE_SLEEP\" ] && sleep \"$FAKE_SLEEP\"\n\
    exit \"${FAKE_EXIT:-0}\"\n";

impl World {
    fn fake_claude(&self) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let program = self.root.join("fake-claude");
        std::fs::write(&program, FAKE_CLAUDE).expect("fake");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let out = self.root.join("fake-out");
        std::fs::create_dir_all(&out).expect("fake out");
        (program, out)
    }

    fn register_in(&self, pid: u32, session: &str, cwd: &Path) {
        let doc = serde_json::json!({"pid": pid, "sessionId": session, "peerProtocol": 1, "startedAt": 1, "cwd": cwd});
        std::fs::write(
            self.config.join("sessions").join(format!("{pid}.json")),
            doc.to_string(),
        )
        .expect("register");
    }

    /// `watch --all --json <extra>` with the fake `claude`.
    fn watch_all(&self, extra: &[&str], sleep: Option<&str>) -> (Output, Vec<Value>) {
        self.watch_all_exiting(extra, sleep, "0")
    }

    /// `watch_all` with a fake `claude` that exits `exit`.
    fn watch_all_exiting(
        &self,
        extra: &[&str],
        sleep: Option<&str>,
        exit: &str,
    ) -> (Output, Vec<Value>) {
        let (program, out) = self.fake_claude();
        let mut args = vec!["watch", "--all", "--json"];
        args.extend_from_slice(extra);
        let mut command = self.command(&args);
        command
            .env("GREENLIFT_LAUNCHER", &program)
            .env("FAKE_OUT", &out)
            .env("FAKE_EXIT", exit);
        if let Some(sleep) = sleep {
            command.env("FAKE_SLEEP", sleep);
        }
        let output = command.output().expect("greenlift runs");
        let rows: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("json: {}{}", text(&output.stdout), text(&output.stderr)));
        (output, rows.as_array().expect("array").clone())
    }

    /// The fake's runs so far, each its lines, waiting up to 10 s for
    /// `expected_runs` of them.
    fn fake_runs(&self, expected_runs: usize) -> Vec<Vec<String>> {
        let out = self.root.join("fake-out");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let runs: Vec<Vec<String>> = std::fs::read_dir(&out)
                .map(|entries| {
                    entries
                        .flatten()
                        .filter(|entry| entry.path().extension().is_none())
                        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
                        .map(|body| body.lines().map(str::to_string).collect())
                        .collect()
                })
                .unwrap_or_default();
            if runs.len() >= expected_runs || std::time::Instant::now() > deadline {
                return runs;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn watch_dir(&self) -> PathBuf {
        self.state.join("watch")
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.watch_dir().join("actions.log")).unwrap_or_default()
    }

    /// Waits until no process carries the session id in its argv.
    fn until_gone(&self) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            let found = Command::new("pgrep")
                .args(["-f", "--", &self.session])
                .stdout(Stdio::null())
                .status()
                .is_ok_and(|status| status.success());
            if !found {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the fake resume of {} never ended", self.session);
    }
}

#[test]
fn a_dead_driver_is_resumed_once_then_waits_then_is_given_up_and_freed() {
    require_pgrep();
    let world = World::new("resume");
    world.claim_aged();
    let cwd = world.root.join("alpha");
    world.register_in(World::gone_pid(), world.s(), &cwd);
    world.transcript(3600);

    let (out, rows) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let dead = row(&rows, world.s());
    assert_eq!(dead["state"], "dead");
    assert_eq!(dead["programme"], "p");
    assert!(
        stderr.contains(&format!("resumed {} (p): pid ", world.s())),
        "{stderr}"
    );
    let runs = world.fake_runs(1);
    assert_eq!(runs.len(), 1, "{runs:?}");
    let run = &runs[0];
    assert_eq!(
        PathBuf::from(&run[0]),
        cwd.canonicalize().expect("canonical"),
        "it runs in the registry's cwd"
    );
    let argv: Vec<&str> = run[1..].iter().map(String::as_str).collect();
    assert_eq!(argv[0], "-p");
    assert!(argv[1].starts_with("greenlift watcher: this session drove p "));
    assert_eq!(
        &argv[2..],
        [
            "--resume",
            world.s(),
            "--output-format",
            "json",
            "--permission-mode",
            "bypassPermissions"
        ]
    );
    assert!(
        world.claim_file().is_some(),
        "a resumed driver keeps its claim"
    );
    let log = world.log();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(
        log.contains(&format!(" p resumed {} (p): pid ", world.s()))
            && log.ends_with(" tickets=t2\n"),
        "{log}"
    );
    assert!(world.watch_dir().join("last-tick").exists());

    // The fake ended: the driver reads dead again, inside its 10 minutes.
    world.until_gone();
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(&format!("waiting {}: resumed 0 min ago", world.s())),
        "{stderr}"
    );
    assert_eq!(world.fake_runs(1).len(), 1, "no second resume");
    assert_eq!(world.log().lines().count(), 1, "waiting is not logged");

    // Three resumes in the window: the watcher gives up and frees.
    let stamp = world.watch_dir().join("resumed").join(world.s());
    let ago = now();
    std::fs::write(
        &stamp,
        serde_json::json!({"first_at": ago - 3600, "last_at": ago - 1200, "count": 3}).to_string(),
    )
    .expect("stamp");
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(&format!("gave up {}: resumed 3 times in 24 h", world.s())),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("freed {}: 1 claims", world.s())),
        "{stderr}"
    );
    assert!(world.claim_file().is_none());
    assert_eq!(world.fake_runs(1).len(), 1);
    let log = world.log();
    assert_eq!(log.lines().count(), 3, "{log}");
    assert!(log.contains(" p gave up "), "{log}");
    assert!(
        log.contains(&format!(" p freed {}: 1 claims tickets=t2", world.s())),
        "{log}"
    ); // The pager's line, once (t19).
    let events = std::fs::read_to_string(world.state.join("orchestrator/events.jsonl"))
        .expect("events.jsonl");
    let given_up: Vec<serde_json::Value> = events
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|line: &serde_json::Value| line["kind"] == "session_given_up")
        .collect();
    assert_eq!(given_up.len(), 1, "{events}");
    assert_eq!(given_up[0]["session"], world.s());
    assert_eq!(given_up[0]["source"], "watch");
    assert_eq!(given_up[0]["programmes"], serde_json::json!(["p"]));
}

#[test]
fn a_resume_that_exits_non_zero_is_logged_failed_once_by_a_later_tick() {
    require_pgrep();
    let world = World::new("resume-fails");
    world.claim_aged();
    let cwd = world.root.join("alpha");
    world.register_in(World::gone_pid(), world.s(), &cwd);
    world.transcript(3600);
    // The fake sleeps past this tick, so its `.exit` is a later tick's.
    let (out, _) = world.watch_all_exiting(&["--end-dead", "--resume"], Some("2"), "3");
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains("failed "), "{stderr}");
    world.until_gone();
    // The detaching shell writes the status once the fake has exited.
    let resumes = world.watch_dir().join("resumes");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let exit_file = loop {
        let found = std::fs::read_dir(&resumes).ok().and_then(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .find(|path| path.extension().is_some_and(|ext| ext == "exit"))
        });
        if let Some(path) = found
            .filter(|path| std::fs::read_to_string(path).is_ok_and(|text| !text.trim().is_empty()))
        {
            break path;
        }
        assert!(std::time::Instant::now() < deadline, "no .exit file");
        std::thread::sleep(Duration::from_millis(100));
    };
    // A root session's resume that failed too.
    let root = &session_id("resume-fails-root");
    let roots = world.watch_dir().join("roots").join("resumes");
    std::fs::create_dir_all(&roots).expect("roots");
    std::fs::write(roots.join(format!("{root}-1.exit")), "143\n").expect("root exit");

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "a failed resume is not the tick's failure: {stderr}"
    );
    let line = format!(
        "failed {}: its resume exited 3 (see {}",
        world.s(),
        exit_file.with_extension("err").display()
    );
    assert!(stderr.contains(&line), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "failed root {root}: its resume exited 143 (likely signal 15)"
        )),
        "{stderr}"
    );
    let log = world.log();
    assert_eq!(log.matches(" - failed ").count(), 2, "{log}");
    assert!(exit_file.with_extension("exit.read").exists());

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    assert!(
        !text(&out.stderr).contains("failed "),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(world.log().matches(" - failed ").count(), 2, "read once");
}

#[test]
fn an_opted_out_driver_is_not_resumed_and_is_freed() {
    require_pgrep();
    let world = World::new("optout");
    world.claim_aged();
    world.register_in(World::gone_pid(), world.s(), &world.root.join("alpha"));
    let opt_out = world.watch_dir().join("no-resume");
    std::fs::create_dir_all(&opt_out).expect("dir");
    std::fs::write(opt_out.join(world.s()), "").expect("marker");
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(&format!("skipped {}: no-resume", world.s())),
        "{stderr}"
    );
    assert!(!stderr.contains("resumed"), "{stderr}");
    assert!(world.fake_runs(0).is_empty());
    assert!(
        stderr.contains(&format!("freed {}: 1 claims", world.s())),
        "an opted-out dead driver is freed as any dead session: {stderr}"
    );
    assert!(world.claim_file().is_none());
}

#[test]
fn a_driver_with_no_transcript_is_not_resumed_and_is_freed() {
    require_pgrep();
    let world = World::new("notranscript");
    world.claim_aged();
    world.register_in(World::gone_pid(), world.s(), &world.root.join("alpha"));
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(&format!("failed {}: no transcript to resume", world.s())),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("freed {}: 1 claims", world.s())),
        "{stderr}"
    );
    assert!(!stderr.contains("resumed"), "{stderr}");
    assert!(world.fake_runs(0).is_empty());
    assert!(
        world.watch_dir().join("resumed").join(world.s()).exists(),
        "the attempt is stamped, so without --end-dead it is not retried every tick"
    );
}

#[test]
fn a_driver_given_up_on_is_freed_on_a_later_tick_too() {
    require_pgrep();
    let world = World::new("gaveup");
    world.claim_aged();
    world.register_in(World::gone_pid(), world.s(), &world.root.join("alpha"));
    world.transcript(3600);
    let resumed = world.watch_dir().join("resumed");
    std::fs::create_dir_all(&resumed).expect("dir");
    let ago = now();
    std::fs::write(
        resumed.join(world.s()),
        serde_json::json!({"first_at": ago - 3600, "last_at": ago - 1200, "count": 3, "gave_up_at": ago - 600}).to_string(),
    )
    .expect("stamp");
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains("gave up"), "said once already: {stderr}");
    assert!(
        !world.state.join("orchestrator/events.jsonl").exists(),
        "no second session_given_up"
    );
    assert!(
        stderr.contains(&format!("freed {}: 1 claims", world.s())),
        "{stderr}"
    );
    assert!(world.claim_file().is_none());
    assert!(world.fake_runs(0).is_empty());
}

#[test]
fn a_driver_with_nowhere_to_run_fails_and_is_freed() {
    require_pgrep();
    let world = World::new("nocwd");
    world.claim_aged();
    world.register(World::gone_pid(), world.s());
    world.transcript(3600);
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "failed {s}: no working directory; resume it with: claude --resume {s}",
            s = world.s()
        )),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("freed {}: 1 claims", world.s())),
        "{stderr}"
    );
    assert!(!stderr.contains("resumed"), "{stderr}");
    assert!(world.fake_runs(0).is_empty());
}

/// Two watchers at once cannot be run here: each one's `pgrep -f <uuid>`
/// finds the other's, so both read the driver alive (the safe direction).
/// The lock they would contend on is held by the test instead.
#[test]
fn a_held_resume_lock_waits_and_the_resume_outlives_the_watcher() {
    require_pgrep();
    let world = World::new("lock");
    world.claim_aged();
    world.register_in(World::gone_pid(), world.s(), &world.root.join("alpha"));
    world.transcript(3600);
    let resumed = world.watch_dir().join("resumed");
    std::fs::create_dir_all(&resumed).expect("dir");
    let held =
        greenlift_core::procs::LockFile::try_acquire(&resumed.join(format!("{}.lock", world.s())))
            .expect("lock")
            .expect("free");
    let (out, _) = world.watch_all(&["--resume"], Some("4"));
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "busy {}: another watch is deciding its resume",
            world.s()
        )),
        "{stderr}"
    );
    assert!(!stderr.contains("resumed"), "{stderr}");
    assert!(
        world.fake_runs(0).is_empty(),
        "no resume while another watcher decides"
    );
    drop(held);

    let (out, _) = world.watch_all(&["--resume"], Some("4"));
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert_eq!(world.fake_runs(1).len(), 1, "{stderr}");
    let alive = Command::new("pgrep")
        .args(["-f", "--", world.s()])
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    assert!(alive, "the resume outlives the watcher");
    world.until_gone();
}

#[test]
fn all_lists_every_programme_with_its_slug_and_takes_no_slug() {
    require_pgrep();
    let mut world = World::new("all");
    world.claim_aged();
    let pid = world.live_pid();
    world.register(pid, world.s());
    let (_, rows) = world.watch(&[]);
    assert!(
        row(&rows, world.s()).get("programme").is_none(),
        "per slug: no programme key"
    );
    let out = world.run(&["watch", "--all"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        format!("p\t{}\tdriver\talive\t-\tt2\t-\n", world.s())
    );
    assert!(
        out.stderr.is_empty(),
        "a quiet listing says nothing: {}",
        text(&out.stderr)
    );
    assert!(!world.watch_dir().exists(), "a listing writes nothing");
    let out = world.run(&["watch", "--all", "p"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let out = world.run(&["watch"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
}

#[test]
fn a_dead_driver_of_a_paused_programme_is_not_resumed_until_the_pause_lifts() {
    require_pgrep();
    let world = World::new("paused");
    world.claim_aged();
    world.register_in(World::gone_pid(), world.s(), &world.root.join("alpha"));
    world.transcript(3600);
    let map = world.root.join("alpha/docs/programmes/p/map.md");
    let body = std::fs::read_to_string(&map).expect("map");
    let with = |until: &str| {
        format!(
            "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\npause = {{ reason = \"wait\", until = \"{until}\" }}\n+++\n{body}"
        )
    };
    std::fs::write(&map, with("2999-01-01")).expect("pause");
    let (out, _) = world.watch_all(&["--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(&format!("skipped {}: paused", world.s())),
        "{stderr}"
    );
    assert!(!stderr.contains("resumed"), "{stderr}");
    assert!(world.fake_runs(0).is_empty());
    assert!(world.claim_file().is_some(), "nothing was freed");
    assert!(
        !world.log().contains("paused"),
        "a paused tick is not logged"
    );

    std::fs::write(&map, with("2000-01-01")).expect("lift");
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains(&format!("resumed {} (p): pid ", world.s())),
        "{stderr}"
    );
}

#[test]
fn a_stopped_orchestrator_frees_a_dead_driver_but_does_not_resume_it() {
    require_pgrep();
    let world = World::new("stopped");
    world.claim_aged();
    world.register_in(World::gone_pid(), world.s(), &world.root.join("alpha"));
    world.transcript(3600);
    let orchestrator = world.state.join("orchestrator");
    std::fs::create_dir_all(&orchestrator).expect("dir");
    // A corrupt stop file fails closed: it is a stop too.
    std::fs::write(orchestrator.join("stop.json"), "{not json").expect("stop");
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains("resumed"), "{stderr}");
    assert!(world.fake_runs(0).is_empty());
    assert!(
        stderr.contains("skipped 1 dead driver(s): orchestrator stopped (unreadable)"),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("freed {}: 1 claims", world.s())),
        "claim freeing is bookkeeping, never gated: {stderr}"
    );
    assert!(world.claim_file().is_none());
}

#[test]
fn a_recorded_actor_with_no_process_is_unknown_and_end_dead_frees_nothing() {
    require_pgrep();
    let world = World::new("actor");
    world.claim_aged();
    world.register(World::gone_pid(), world.s());
    let (_, rows) = world.watch(&[]);
    assert_eq!(row(&rows, world.s())["state"], "dead", "without the record");

    let launches = world.state.join("launches");
    std::fs::create_dir_all(&launches).expect("launches");
    let record = serde_json::json!({
        "version": 1, "repo": "alpha", "repo_key": "k", "slug": "p",
        "ticket": "t2", "session": world.s(), "driver": OTHER,
        "pid": null, "started": null, "launcher_pid": null,
        "launched_at": now() - 600, "actor": true,
        "resume": format!("kubectl-ate resume {}", world.s()),
    });
    let file = launches.join(format!("{}.launch.json", world.s()));
    std::fs::write(&file, record.to_string()).expect("record");

    let (out, rows) = world.watch(&["--end-dead"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let actor = row(&rows, world.s());
    assert_eq!(actor["state"], "unknown");
    assert_eq!(actor["actor"], true);
    assert_eq!(actor["resume"], format!("kubectl-ate resume {}", world.s()));
    let stderr = text(&out.stderr);
    assert!(
        !stderr.contains(&format!("freed {}", world.s())),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("unknown {}", world.s())),
        "{stderr}"
    );
    assert!(
        world.claim_file().is_some(),
        "an actor's claim is never freed"
    );

    // An unreadable record stops the watch: nothing is judged or freed.
    std::fs::write(&file, "{").expect("corrupt");
    let out = world.run(&["watch", "p", "--dir", &world.repo(), "--end-dead"]);
    assert_ne!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        world.claim_file().is_some(),
        "nothing freed on a bad record"
    );
}

// --- fleet-orchestrator t21: root sessions ---

impl World {
    /// A hook state line for `session`, as t26's writer appends it.
    fn state_line(&self, session: &str, state: &str, pid: u32, entrypoint: &str) {
        let dir = self.state.join("sessions");
        std::fs::create_dir_all(&dir).expect("sessions dir");
        let line = serde_json::json!({
            "at": now(), "state": state, "kind": null, "pid": pid,
            "procStart": "1.0", "cwd": self.root.join("alpha"), "entrypoint": entrypoint,
        });
        std::fs::write(dir.join(format!("{session}.state")), format!("{line}\n")).expect("state");
    }

    /// A clear-relay log whose last cycle failed on `prompt`.
    fn stuck_relay(&self, session: &str, prompt: &str) {
        let dir = self.root.join("xdg/greenbelay/clear-relay");
        std::fs::create_dir_all(&dir).expect("relay dir");
        let ms = now() * 1000;
        let arm = serde_json::json!({"event": "arm", "session": session, "time": ms - 10_000});
        let failure = serde_json::json!({
            "event": "failure", "failure": {"kind": "clear-refused"}, "prompt": prompt,
            "session": session, "cwd": self.root.join("alpha"), "time": ms,
        });
        std::fs::write(
            dir.join(format!("{session}.jsonl")),
            format!("{arm}\n{failure}\n"),
        )
        .expect("relay log");
    }

    /// A clear-relay log whose cycle failed after its `/clear`, naming the
    /// session the clear left the process under.
    fn stuck_relay_after_clear(&self, session: &str, prompt: &str, successor: &str) {
        let dir = self.root.join("xdg/greenbelay/clear-relay");
        std::fs::create_dir_all(&dir).expect("relay dir");
        let ms = now() * 1000;
        let arm =
            serde_json::json!({"v": 1, "event": "arm", "session": session, "time": ms - 10_000});
        let clear = serde_json::json!({
            "v": 1, "event": "clear", "successor": successor, "session": session, "time": ms - 5_000,
        });
        let failure = serde_json::json!({
            "v": 1, "event": "failure", "failure": {"kind": "threw"}, "prompt": prompt,
            "successor": successor, "session": session, "cwd": self.root.join("alpha"), "time": ms,
        });
        std::fs::write(
            dir.join(format!("{session}.jsonl")),
            format!("{arm}\n{clear}\n{failure}\n"),
        )
        .expect("relay log");
    }

    /// A live process, this test's own, registered as the person's
    /// interactive session `session`.
    fn register_live_cli(&self, session: &str) {
        let pid = std::process::id();
        let doc = serde_json::json!({
            "pid": pid, "sessionId": session, "peerProtocol": 1, "startedAt": 1,
            "cwd": self.root.join("alpha"), "entrypoint": "cli", "kind": "interactive",
        });
        std::fs::write(
            self.config.join("sessions").join(format!("{pid}.json")),
            doc.to_string(),
        )
        .expect("register");
    }

    fn roots_json(&self) -> Vec<Value> {
        let text =
            std::fs::read_to_string(self.watch_dir().join("roots.json")).expect("roots.json");
        serde_json::from_str::<Value>(&text)
            .expect("json")
            .as_array()
            .expect("array")
            .clone()
    }
}

#[test]
fn a_dead_detached_root_session_is_resumed_once_then_waits_its_ladder() {
    require_pgrep();
    let world = World::new("root-resume");
    let gone = World::gone_pid();
    world.register_in(gone, world.s(), &world.root.join("alpha"));
    world.state_line(world.s(), "working", gone, "sdk-cli");
    world.transcript(60);

    let (out, rows) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(rows.is_empty(), "no claim: no row on stdout");
    assert!(
        stderr.contains(&format!("resumed root {}: pid ", world.s())),
        "{stderr}"
    );
    let runs = world.fake_runs(1);
    assert_eq!(runs.len(), 1, "{runs:?}");
    let argv: Vec<&str> = runs[0][1..].iter().map(String::as_str).collect();
    assert!(argv[1].starts_with("greenlift tick: this session's process was found dead"));
    assert_eq!(argv[2..4], ["--resume", world.s()]);
    world.until_gone();

    // Within its first minute: no second resume, and nothing said.
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert!(!stderr.contains("root"), "{stderr}");
    assert_eq!(world.fake_runs(1).len(), 1);
    let log = world.log();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(
        log.contains(&format!(" - resumed root {}: pid ", world.s())),
        "{log}"
    );
    let roots = world.roots_json();
    assert_eq!(roots[0]["state"], "dead");
    assert_eq!(roots[0]["attached"], false);
}

/// A fake `herdr` that opens any pane asked of it, writes each call to
/// `$HERDR_CALLS`, and sends its parent `$HERDR_SIGNAL` at the first `pane run`.
const FAKE_HERDR: &str = "#!/bin/sh\n\
    first=1\n\
    grep -q '^pane run' \"$HERDR_CALLS\" 2>/dev/null && first=\n\
    echo \"$1 $2\" >> \"$HERDR_CALLS\"\n\
    case \"$1 $2\" in\n\
    'workspace create') echo '{\"result\":{\"workspace\":{\"workspace_id\":\"w1\"},\"tab\":{\"tab_id\":\"w1:t1\"},\"root_pane\":{\"pane_id\":\"w1:p1\"}}}' ;;\n\
    'pane run') [ -n \"$first\" ] && kill -\"$HERDR_SIGNAL\" $PPID ;;\n\
    esac\n\
    exit 0\n";

/// Runs a `tick` over `sessions` dead root sessions and one stuck relay, and
/// signals it with `signal` as the first resume opens its viewer pane, which
/// the tick waits for before the next start. The tick must exit `exit`, having
/// resumed the first session and started nothing after; the next pass takes
/// the rest.
fn a_signalled_root_pass_starts_nothing_more(sessions: usize, signal: &str, exit: i32) {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;
    require_pgrep();
    let world = World::new(&format!("root-signal-{sessions}-{signal}"));
    let mut roots: Vec<String> = (0..sessions)
        .map(|at| session_id(&format!("root-signal-{sessions}-{signal}-{at}")))
        .collect();
    // The order the tick resumes them in.
    roots.sort();
    let projects = world.config.join("projects").join("-alpha");
    std::fs::create_dir_all(&projects).expect("projects");
    for session in &roots {
        let gone = World::gone_pid();
        world.register_in(gone, session, &world.root.join("alpha"));
        world.state_line(session, "working", gone, "sdk-cli");
        std::fs::write(projects.join(format!("{session}.jsonl")), "{}\n").expect("transcript");
    }
    world.stuck_relay(world.s(), "do the next thing");
    let herdr = world.root.join("fake-herdr");
    let herdr_calls = world.root.join("herdr-calls");
    std::fs::write(&herdr, FAKE_HERDR).expect("fake herdr");
    std::fs::set_permissions(&herdr, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let (program, fake_out) = world.fake_claude();
    let mut tick = world.command(&["tick", "--root", world.root.to_str().expect("utf8")]);
    tick.env("GREENLIFT_LAUNCHER", &program)
        .env("FAKE_OUT", &fake_out)
        .env("GREENLIFT_HERDR", &herdr)
        .env("HERDR_CALLS", &herdr_calls)
        .env("HERDR_SIGNAL", signal);
    // A suite started in the background may ignore SIGINT, and the tick keeps
    // an inherited ignore.
    // SAFETY: `signal` is async-signal-safe, and nothing else runs between
    // the fork and the exec.
    unsafe {
        tick.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            Ok(())
        });
    }
    let out = tick.output().expect("greenlift runs");
    let stderr = text(&out.stderr);

    let calls = std::fs::read_to_string(&herdr_calls).unwrap_or_default();
    assert!(calls.contains("pane run"), "no pane opened: {stderr}");
    assert!(
        calls.ends_with("pane run\n") && calls.matches("pane run").count() == 1,
        "herdr is asked nothing after the signal: {calls}"
    );
    assert_eq!(out.status.code(), Some(exit), "{stderr}");
    let log = world.log();
    let started: Vec<&str> = log
        .lines()
        .filter(|line| line.contains(" - resumed root ") || line.contains(" - relayed "))
        .collect();
    assert_eq!(started.len(), 1, "{log}\n{stderr}");
    assert!(
        started[0].contains(&format!(" - resumed root {}: pid ", roots[0])),
        "{log}"
    );
    // A session never reached spends no step of its ladder.
    let resumed = world.watch_dir().join("roots/resumed");
    for session in &roots[1..] {
        assert!(!resumed.join(session).exists(), "{session} was resumed");
    }
    // Nor does the relay spend an attempt: its key is written before a spawn.
    let store = world.state.join("drive/_roots/events.json");
    assert!(!store.exists(), "the relay has an entry");
    assert!(
        stderr.contains("the next tick takes what the watch did not start"),
        "{stderr}"
    );

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        !stderr.contains(&format!("resumed root {}", roots[0])),
        "{stderr}"
    );
    for session in &roots[1..] {
        let line = format!("resumed root {session}: pid ");
        assert!(stderr.contains(&line), "{stderr}");
    }
    let line = format!("relayed {}: fresh session ", world.s());
    assert!(stderr.contains(&line), "{stderr}");
    assert!(store.exists(), "the relay's entry is in the root store");
}

#[test]
fn a_sigterm_after_the_first_root_resume_resumes_no_further_one() {
    a_signalled_root_pass_starts_nothing_more(2, "TERM", 143);
}

#[test]
fn a_ctrl_c_after_the_last_root_resume_starts_no_run() {
    a_signalled_root_pass_starts_nothing_more(1, "INT", 130);
}

#[test]
fn an_attached_root_session_is_left_alone_and_listed() {
    require_pgrep();
    let world = World::new("root-attached");
    let gone = World::gone_pid();
    world.register_in(gone, world.s(), &world.root.join("alpha"));
    world.state_line(world.s(), "working", gone, "cli");
    world.transcript(60);
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.fake_runs(0).is_empty());
    assert!(world.log().is_empty());
    let roots = world.roots_json();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0]["session"], world.s());
    assert_eq!(roots[0]["attached"], true);
}

#[test]
fn a_stuck_relay_starts_one_fresh_session_and_a_drive_line_none() {
    let world = World::new("root-relay");
    let relay = &session_id("root-relay-line");
    let drive = &session_id("root-relay-drive");
    world.stuck_relay(relay, "implement docs/plans/x.md in alpha");
    world.stuck_relay(drive, "resume alpha p drive: t2");

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(&format!("relayed {relay}: fresh session ")),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!(
            "skipped relay {drive}: a drive line, the tick drives it"
        )),
        "{stderr}"
    );
    let runs = world.fake_runs(1);
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0][1], "-p");
    assert_eq!(runs[0][2], "implement docs/plans/x.md in alpha");

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert!(!stderr.contains("relay"), "said once: {stderr}");
    assert_eq!(world.fake_runs(1).len(), 1, "once per line");
    let log = world.log();
    assert_eq!(log.lines().count(), 2, "{log}");
    assert!(
        log.contains(" - relayed ") && log.contains(" - skipped relay "),
        "{log}"
    );
    let store =
        std::fs::read_to_string(world.state.join("drive/_roots/events.json")).expect("root store");
    assert!(store.contains(&format!("relay:{relay}:")), "{store}");
}

#[test]
fn a_stuck_relay_whose_successor_is_the_persons_live_session_starts_nothing() {
    let world = World::new("root-relay-successor");
    let cleared = &session_id("root-relay-cleared");
    let successor = &session_id("root-relay-successor-live");
    let orphan = &session_id("root-relay-orphan");
    let gone = &session_id("root-relay-successor-gone");
    world.stuck_relay_after_clear(cleared, "/loop babysit", successor);
    world.stuck_relay_after_clear(orphan, "/loop orphan", gone);
    world.register_live_cli(successor);
    let newer = &session_id("root-relay-newer-format");
    let failure = serde_json::json!({
        "v": 2, "event": "failure", "failure": {"kind": "threw"}, "prompt": "/loop newer",
        "session": newer, "time": now() * 1000,
    });
    std::fs::write(
        world
            .root
            .join(format!("xdg/greenbelay/clear-relay/{newer}.jsonl")),
        format!("{failure}\n"),
    )
    .expect("relay log");

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains(cleared.as_str()), "{stderr}");
    assert!(
        stderr.contains(&format!("relayed {orphan}: fresh session ")),
        "a successor nowhere live still relays: {stderr}"
    );
    let runs = world.fake_runs(1);
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0][2], "/loop orphan", "the one run is the orphan's");
    assert!(
        stderr.contains(&format!(
            "skipped relay {newer}: its clear-relay log is version 2"
        )),
        "{stderr}"
    );
}

#[test]
fn a_stopped_orchestrator_starts_nothing_for_a_root_session() {
    require_pgrep();
    let world = World::new("root-stopped");
    let gone = World::gone_pid();
    world.register_in(gone, world.s(), &world.root.join("alpha"));
    world.state_line(world.s(), "working", gone, "sdk-cli");
    world.transcript(60);
    let relay = session_id("root-stopped-relay");
    world.stuck_relay(&relay, "implement x");
    let orchestrator = world.state.join("orchestrator");
    std::fs::create_dir_all(&orchestrator).expect("dir");
    std::fs::write(orchestrator.join("stop.json"), "{not json").expect("stop");

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains(&format!(
            "would resume root {}: orchestrator stopped",
            world.s()
        )),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("would relay {}", &relay[..8])),
        "{stderr}"
    );
    assert!(world.fake_runs(0).is_empty());
    assert!(world.log().is_empty());
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    assert!(!text(&out.stderr).contains("would"), "said once per stop");
}

#[test]
fn a_root_session_resumed_on_every_step_is_given_up_once() {
    require_pgrep();
    let world = World::new("root-gave-up");
    let gone = World::gone_pid();
    world.register_in(gone, world.s(), &world.root.join("alpha"));
    world.state_line(world.s(), "working", gone, "sdk-cli");
    world.transcript(60);
    let resumed = world.watch_dir().join("roots/resumed");
    std::fs::create_dir_all(&resumed).expect("dir");
    let ago = now() - 600;
    let stamp = serde_json::json!({"first_at": ago - 400, "last_at": ago, "count": 3});
    std::fs::write(resumed.join(world.s()), stamp.to_string()).expect("stamp");

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let cwd = world.root.join("alpha");
    assert!(
        stderr.contains(&format!(
            "gave up root {}: resumed 3 times; resume it with: cd {} && claude --resume {}",
            world.s(),
            cwd.display(),
            world.s()
        )),
        "{stderr}"
    );
    assert!(world.fake_runs(0).is_empty());
    let events = world.state.join("orchestrator/events.jsonl");
    let read_events = || std::fs::read_to_string(&events).unwrap_or_default();
    let first = read_events();
    assert_eq!(first.lines().count(), 1, "{first}");
    let line: Value = serde_json::from_str(first.trim()).expect("event json");
    assert_eq!(line["kind"], "session_given_up");
    assert_eq!(line["source"], "root");
    assert_eq!(line["session"], world.s());

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    assert!(!text(&out.stderr).contains("gave up"), "said once");
    assert_eq!(read_events(), first, "appended once");
    assert_eq!(world.log().lines().count(), 1);
}

impl World {
    /// A `sleep` with no controlling terminal (a new session, by perl's
    /// `setsid`), as a headless `claude -p` runs; killed when the world
    /// drops. Panics when perl is missing or the process never execs.
    fn detached_pid(&mut self) -> u32 {
        let child = Command::new("perl")
            .args(["-MPOSIX", "-e", "POSIX::setsid(); exec 'sleep', '300'"])
            .stdin(Stdio::null())
            .spawn()
            .expect("this test needs perl");
        let pid = child.id();
        self.children.push(child);
        // Polls until the exec, which comes after the setsid.
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            let comm = Command::new("ps")
                .args(["-o", "comm=", "-p", &pid.to_string()])
                .output()
                .expect("ps runs");
            if text(&comm.stdout).trim().ends_with("sleep") {
                return pid;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("perl never ran its `sleep`");
    }
}

#[test]
fn a_waiting_headless_session_is_handed_to_one_model_run() {
    let mut world = World::new("root-wait");
    let pid = world.detached_pid();
    let start = greenlift_core::procs::start_time(pid).expect("start time");
    world.register_in(pid, world.s(), &world.root.join("alpha"));
    let dir = world.state.join("sessions");
    std::fs::create_dir_all(&dir).expect("sessions dir");
    let line = serde_json::json!({
        "at": now(), "state": "waiting", "kind": "permission_prompt", "pid": pid,
        "procStart": start, "cwd": world.root.join("alpha"), "entrypoint": "sdk-cli",
    });
    std::fs::write(
        dir.join(format!("{}.state", world.s())),
        format!("{line}\n"),
    )
    .expect("state");

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "handed {}: waiting (permission_prompt), model run ",
            world.s()
        )),
        "{stderr}"
    );
    let runs = world.fake_runs(1);
    assert_eq!(runs.len(), 1, "{runs:?}");
    let model = runs[0]
        .iter()
        .position(|arg| arg == "--model")
        .expect("--model");
    assert_eq!(runs[0][model + 1], "opus");
    let store =
        std::fs::read_to_string(world.state.join("drive/_roots/events.json")).expect("root store");
    assert!(store.contains(&format!("wait:{}:", world.s())), "{store}");

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    assert!(
        !text(&out.stderr).contains("handed"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(world.fake_runs(1).len(), 1, "one run per wait");
    assert_eq!(world.log().lines().count(), 1, "{}", world.log());
}

#[test]
fn a_relay_whose_spawn_fails_is_retried_three_times_then_said_once() {
    let world = World::new("root-spawn-fails");
    let relay = &session_id("root-spawn-fails-relay");
    world.stuck_relay(relay, "implement x");
    let tick = || {
        world
            .command(&["watch", "--all", "--json", "--end-dead", "--resume"])
            .env("GREENLIFT_LAUNCHER", world.root.join("no-such-claude"))
            .output()
            .expect("greenlift runs")
    };
    for attempt in 1..=3 {
        let out = tick();
        let stderr = text(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "attempt {attempt}: {stderr}");
        assert!(stderr.contains(&format!("failed {relay}: ")), "{stderr}");
    }
    let out = tick();
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains(&format!(
            "failed {relay}: its relay run failed to start 3 times; nothing starts it again"
        )),
        "given up once: {stderr}"
    );
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    let out = tick();
    assert!(
        !text(&out.stderr).contains(relay),
        "nothing more: {}",
        text(&out.stderr)
    );
    let store =
        std::fs::read_to_string(world.state.join("drive/_roots/events.json")).expect("root store");
    assert!(
        store.contains("\"attempts\": 3") || store.contains("\"attempts\":3"),
        "{store}"
    );
}

#[test]
fn past_downshift_all_the_root_runs_move_to_the_cheaper_model() {
    let mut world = World::new("root-budget");
    let pid = world.detached_pid();
    let orchestrator = world.state.join("orchestrator");
    std::fs::create_dir_all(&orchestrator).expect("dir");
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let budget = serde_json::json!({"day": today, "step": "downshift_all"});
    std::fs::write(orchestrator.join("budget.json"), budget.to_string()).expect("budget");
    let start = greenlift_core::procs::start_time(pid).expect("start time");
    world.register_in(pid, world.s(), &world.root.join("alpha"));
    let dir = world.state.join("sessions");
    std::fs::create_dir_all(&dir).expect("sessions dir");
    let line = serde_json::json!({
        "at": now(), "state": "waiting", "kind": "permission_prompt", "pid": pid,
        "procStart": start, "cwd": world.root.join("alpha"), "entrypoint": "sdk-cli",
    });
    std::fs::write(
        dir.join(format!("{}.state", world.s())),
        format!("{line}\n"),
    )
    .expect("state");
    world.stuck_relay(&session_id("root-budget-relay"), "implement x");

    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let runs = world.fake_runs(2);
    assert_eq!(runs.len(), 2, "{runs:?}");
    for run in &runs {
        let model = run
            .iter()
            .position(|arg| arg == "--model")
            .expect("--model");
        assert_eq!(run[model + 1], "sonnet", "{run:?}");
    }
}

// --- fleet-orchestrator t34: the notional budget follows the windows ---

/// A window step raised an hour ago, yesterday, holds past midnight until
/// the tick measures the window again: with no spend in it, the tick lifts
/// the step with one `budget_lift` and records today's total for the pace.
#[test]
fn a_window_step_carried_past_midnight_lifts_when_the_tick_measures_it() {
    let world = World::new("budget-window");
    let orchestrator = world.state.join("orchestrator");
    std::fs::create_dir_all(&orchestrator).expect("dir");
    let an_hour_ago = chrono::Utc::now() - chrono::Duration::hours(1);
    let yesterday = (chrono::Utc::now() - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    let budget = serde_json::json!({
        "day": yesterday, "step": "downshift", "day_step": "normal",
        "window_step": "downshift", "cause": "5h", "at": an_hour_ago.to_rfc3339(),
    });
    std::fs::write(orchestrator.join("budget.json"), budget.to_string()).expect("budget");

    let (out, _) = world.watch_all(&["--end-dead"], None);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let events = std::fs::read_to_string(orchestrator.join("events.jsonl")).unwrap_or_default();
    let lifts: Vec<Value> = events
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|line| line["kind"] == "budget_lift")
        .collect();
    assert_eq!(lifts.len(), 1, "{events}\n{}", text(&out.stderr));
    assert_eq!(lifts[0]["window"], "5h");
    assert_eq!(
        lifts[0]["message"],
        "5-hour window rolled: downshift -> normal"
    );
    let record: Value = serde_json::from_str(
        &std::fs::read_to_string(orchestrator.join("budget.json")).expect("record"),
    )
    .expect("json");
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    assert_eq!(record["day"], today.as_str());
    assert_eq!(record["step"], "normal");
    assert_eq!(record["days"][today.as_str()], 0);
}

// --- fleet-orchestrator t32: a held wait run is paged ---

impl World {
    /// A waiting headless session handed to its model run, whose fake run
    /// has ended. Its wait began 25 h ago (the line's `at`; the file is
    /// fresh, so the tick still sees it). Returns the run's id and the root
    /// store's runs directory.
    fn ended_wait_run(&mut self) -> (String, PathBuf) {
        let pid = self.detached_pid();
        let start = greenlift_core::procs::start_time(pid).expect("start time");
        self.register_in(pid, self.s(), &self.root.join("alpha"));
        let dir = self.state.join("sessions");
        std::fs::create_dir_all(&dir).expect("sessions dir");
        let line = serde_json::json!({
            "at": now() - 25 * 3600, "state": "waiting", "kind": "permission_prompt",
            "pid": pid, "procStart": start, "cwd": self.root.join("alpha"),
            "entrypoint": "sdk-cli",
        });
        std::fs::write(dir.join(format!("{}.state", self.s())), format!("{line}\n"))
            .expect("state");
        let (out, _) = self.watch_all(&["--end-dead", "--resume"], None);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let (run, entry) = self.wait_entry();
        let runs = self.state.join("drive/_roots/runs");
        let exit = runs.join(format!("{run}.exit"));
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let ended = std::fs::metadata(&exit).is_ok_and(|meta| meta.len() > 0);
            let gone = entry["pid"].as_u64().is_none_or(|pid| {
                !Command::new("ps")
                    .args(["-p", &pid.to_string()])
                    .stdout(Stdio::null())
                    .status()
                    .is_ok_and(|status| status.success())
            });
            if ended && gone {
                return (run, runs);
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the fake run never ended"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The run id and entry of this world's wait in the root store.
    fn wait_entry(&self) -> (String, Value) {
        let text =
            std::fs::read_to_string(self.state.join("drive/_roots/events.json")).expect("store");
        let store: Value = serde_json::from_str(&text).expect("store json");
        let (_, entry) = store["events"]
            .as_object()
            .expect("events")
            .iter()
            .find(|(key, _)| key.starts_with(&format!("wait:{}:", self.s())))
            .expect("the wait's entry");
        (
            entry["session"].as_str().expect("run").to_string(),
            entry.clone(),
        )
    }

    fn events_jsonl(&self) -> String {
        std::fs::read_to_string(self.state.join("orchestrator/events.jsonl")).unwrap_or_default()
    }
}

/// A Claude Code `-p --output-format json` result of `run` ending `last`.
fn result_of(run: &str, last: &str) -> String {
    serde_json::json!({"type": "result", "is_error": false, "session_id": run,
                       "result": format!("Read the transcript.\n{last}")})
    .to_string()
}

#[test]
fn a_wait_run_that_ends_held_appends_one_wait_held_line() {
    let mut world = World::new("root-wait-held");
    let (run, runs) = world.ended_wait_run();
    std::fs::write(
        runs.join(format!("{run}.json")),
        result_of(&run, "HELD needs a secret"),
    )
    .expect("result");

    // An events file that cannot be appended: said, not paged, kept.
    let events = world.state.join("orchestrator/events.jsonl");
    std::fs::create_dir_all(&events).expect("events as a directory");
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "failed {}: its wait run {run} held, and was not paged: ",
            world.s()
        )),
        "{stderr}"
    );
    assert_eq!(world.wait_entry().1["emitted"], false);
    std::fs::remove_dir(&events).expect("events back");

    // The kill switch stands: the page is still appended, once.
    std::fs::write(world.state.join("orchestrator/stop.json"), "{not json").expect("stop");
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let cwd = world.root.join("alpha");
    assert!(
        stderr.contains(&format!(
            "held wait {}: run {run} held: needs a secret; once its process ends, resume it with: cd {} && claude --resume {}",
            world.s(),
            cwd.display(),
            world.s()
        )),
        "{stderr}"
    );
    let first = world.events_jsonl();
    assert_eq!(first.lines().count(), 1, "{first}");
    let line: Value = serde_json::from_str(first.trim()).expect("event json");
    assert_eq!(line["kind"], "wait_held");
    assert_eq!(line["source"], "root");
    assert_eq!(line["session"], world.s());
    assert_eq!(line["run"], run.as_str());
    assert_eq!(line["reason"], "needs a secret");
    assert_eq!(line["cwd"], cwd.to_string_lossy().as_ref());
    let event = line["event"].as_str().expect("event");
    assert_eq!(
        event,
        format!(
            "wait:{}:{}",
            world.s(),
            line["wait_at"].as_i64().expect("wait_at")
        )
    );
    let at =
        chrono::DateTime::parse_from_rfc3339(line["at"].as_str().expect("at")).expect("rfc3339");
    assert!(
        (now() - at.timestamp()).abs() < 60,
        "at is the harvest's time"
    );
    assert!(
        line["wait_at"].as_i64().expect("wait_at") <= now() - 25 * 3600 + 60,
        "the wait's own time, 25 h old"
    );
    assert_eq!(world.wait_entry().1["emitted"], true);
    assert!(world.log().contains(" - held wait "), "{}", world.log());

    // A wait 25 h old still pages: freshness reads the harvest's `at`.
    let today = chrono::Utc::now();
    let page = greenlift_programme::programme::notify::page_of(&line, today).expect("a page");
    assert_eq!(page.identity, format!("wait_held {event}"));
    assert!(page
        .text
        .starts_with(&format!("HELD WAIT {} - needs a secret\n", world.s())));
    let mut digest = greenlift_programme::programme::notify::DigestInput {
        day: today.format("%Y-%m-%d").to_string(),
        ..Default::default()
    };
    digest.add_events(std::slice::from_ref(&line));
    assert_eq!(digest.held, [format!("wait {}", world.s())]);

    // Running again, the kill switch lifted: nothing more.
    std::fs::remove_file(world.state.join("orchestrator/stop.json")).expect("lift");
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(!text(&out.stderr).contains("held wait"), "said once");
    assert_eq!(world.events_jsonl(), first, "appended once");
}

#[test]
fn a_wait_run_with_no_report_stays_unjudged_and_one_done_is_judged_silently() {
    let mut world = World::new("root-wait-done");
    let (run, runs) = world.ended_wait_run();
    let result = runs.join(format!("{run}.json"));
    for unjudged in [
        result_of(&run, "no last line"),
        result_of("another-session", "HELD not this run's"),
    ] {
        std::fs::write(&result, unjudged).expect("result");
        let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert!(world.events_jsonl().is_empty());
        assert_eq!(world.wait_entry().1["emitted"], false);
    }
    std::fs::write(&result, result_of(&run, "DONE resumed")).expect("result");
    let (out, _) = world.watch_all(&["--end-dead", "--resume"], None);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.events_jsonl().is_empty());
    assert_eq!(world.wait_entry().1["emitted"], true);
    assert!(!world.log().contains("held wait"), "{}", world.log());
}

impl World {
    /// A launch record of this test's session on `t2` of programme `p`, its
    /// process a `sleep` of the test's own, and an empty `.exit`.
    fn launched(&mut self) -> u32 {
        let pid = self.live_pid();
        let common = std::fs::canonicalize(self.root.join("alpha/.git")).expect("git dir");
        let launches = record::launches_dir(&self.state);
        record::write(
            &launches,
            &record::LaunchRecord {
                version: record::RECORD_VERSION,
                repo: "alpha".into(),
                repo_key: repo_key(&common),
                slug: "p".into(),
                ticket: "t2".into(),
                session: self.session.clone(),
                driver: "d".into(),
                pid: Some(pid),
                started: None,
                launcher_pid: None,
                launched_at: now(),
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
        std::fs::write(record::exit_path(&launches, &self.session), "").expect("exit");
        pid
    }

    /// Origin's default branch, as last fetched, holds `t2` with `status`.
    fn origin_holds_t2(&self, status: &str) {
        let repo = self.root.join("alpha");
        let ticket = TICKET.replace("\"open\"", &format!("\"{status}\""));
        std::fs::write(repo.join("docs/programmes/p/t2.md"), ticket).expect("ticket");
        git(&repo, &["commit", "-q", "--allow-empty", "-am", "t2"]);
        git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    }

    fn list_repository(&self) {
        self.list_checkout(&self.repo());
    }

    fn list_checkout(&self, path: &str) {
        let dir = self.state.join("orchestrator");
        std::fs::create_dir_all(&dir).expect("orchestrator");
        let doc = serde_json::json!({"version": 1, "repos": {path: {"origin": "o"}}});
        std::fs::write(dir.join("repos.json"), doc.to_string()).expect("repos.json");
    }
}

#[test]
fn a_running_session_with_no_claim_is_listed_with_a_mark_and_only_listed() {
    require_pgrep();
    let mut world = World::new("unclaimed");
    let pid = world.launched();
    world.origin_holds_t2("open");
    let repo = world.repo();
    let (out, rows) = world.watch(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let found = row(&rows, world.s());
    assert_eq!(found["state"], "alive", "{found}");
    assert_eq!(found["role"], "ticket", "{found}");
    assert_eq!(found["tickets"], serde_json::json!(["t2"]));
    assert_eq!(found["pid"], pid);
    assert_eq!(found["mark"], "no_claim");
    let line = format!(
        "unclaimed {}: pid {pid} still runs for p t2 and takes a host place; look: `ps -ww -o etime,command -p {pid}`; if it shows this session and it hangs, `kill {pid}` frees the place",
        world.s()
    );
    assert!(text(&out.stderr).contains(&line), "{}", text(&out.stderr));

    let ended = world.state.join("claims").join("ended");
    std::fs::create_dir_all(&ended).expect("ended dir");
    std::fs::write(ended.join(world.s()), now().to_string()).expect("tombstone");
    world.origin_holds_t2("closed");
    let (_, rows) = world.watch(&[]);
    let found = row(&rows, world.s());
    assert_eq!(found["state"], "alive", "a tombstone changes nothing");
    assert_eq!(found["mark"], "ticket_closed");
    let out = world.run(&["watch", "p", "--dir", &repo]);
    assert_eq!(
        text(&out.stdout),
        format!("{}\tticket\talive\t-\tt2\tticket closed\n", world.s())
    );

    world.transcript(31 * 60 + 5);
    let (out, rows) = world.watch(&["--end-dead"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(row(&rows, world.s())["state"], "silent");
    let stderr = text(&out.stderr);
    assert!(!stderr.contains("unclaimed"), "{stderr}");
    assert!(!stderr.contains("freed"), "{stderr}");
}

#[test]
fn all_lists_a_programme_with_no_claim_left_and_reads_its_ticket_from_the_list() {
    require_pgrep();
    let mut world = World::new("unclaimed-all");
    world.launched();
    world.origin_holds_t2("closed");
    let out = world.run(&["watch", "--all"]);
    assert_eq!(
        text(&out.stdout),
        format!("p\t{}\tticket\talive\t-\tt2\tno claim\n", world.s()),
        "no listed checkout: the ticket is not read"
    );
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("no checkout of alpha is known here"),
        "{stderr}"
    );
    let broken = world.root.join("broken").join("alpha");
    std::fs::create_dir_all(&broken).expect("broken checkout");
    std::fs::write(broken.join(".git"), "not a git file").expect("broken .git");
    world.list_checkout(&broken.display().to_string());
    let stderr = text(&world.run(&["watch", "--all"]).stderr);
    assert!(
        stderr.contains(&format!(
            "checkout {} of alpha not read: ",
            broken.display()
        )),
        "{stderr}"
    );
    assert!(!stderr.contains("no checkout of"), "{stderr}");
    world.list_repository();
    let out = world.run(&["watch", "--all"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        format!("p\t{}\tticket\talive\t-\tt2\tticket closed\n", world.s())
    );
}

#[test]
fn a_claimed_running_session_is_listed_once_with_no_mark() {
    require_pgrep();
    let mut world = World::new("claimed-run");
    world.claim_aged();
    let pid = world.launched();
    world.register(pid, world.s());
    let repo = world.repo();
    let out = world.run(&["watch", "p", "--dir", &repo]);
    assert_eq!(
        text(&out.stdout),
        format!("{}\tdriver\talive\t-\tt2\t-\n", world.s())
    );
    let (_, rows) = world.watch(&[]);
    assert!(row(&rows, world.s()).get("mark").is_none(), "{rows:?}");

    let ended = world.state.join("claims").join("ended");
    std::fs::create_dir_all(&ended).expect("ended dir");
    std::fs::write(ended.join(world.s()), now().to_string()).expect("tombstone");
    let (out, rows) = world.watch(&[]);
    assert_eq!(row(&rows, world.s())["state"], "ended", "{rows:?}");
    let line = format!("ended {}: pid {pid} still runs for p t2", world.s());
    assert!(text(&out.stderr).contains(&line), "{}", text(&out.stderr));
}

#[test]
fn a_running_driver_that_handed_its_claim_on_gets_one_line_naming_its_ticket() {
    require_pgrep();
    let mut world = World::new("handed-run");
    world.claim_aged();
    let path = world.claim_file().expect("claim file");
    let handed: String = std::fs::read_to_string(&path)
        .expect("claim")
        .lines()
        .filter(|line| !line.starts_with("session") && !line.starts_with("from"))
        .map(|line| format!("{line}\n"))
        .collect();
    let holder = "0b9fcf4a-00b0-4ea6-a168-9a67e3c1069c";
    std::fs::write(
        &path,
        format!("session = \"{holder}\"\nfrom = \"{}\"\n{handed}", world.s()),
    )
    .expect("hand on");
    let pid = world.launched();
    let ended = world.state.join("claims").join("ended");
    std::fs::create_dir_all(&ended).expect("ended dir");
    std::fs::write(ended.join(world.s()), now().to_string()).expect("tombstone");
    let (out, rows) = world.watch(&[]);
    assert!(
        rows.iter().any(|row| row["session"] == world.s()
            && row["role"] == "driver"
            && row["state"] == "ended"),
        "{rows:?}"
    );
    let stderr = text(&out.stderr);
    let lines: Vec<&str> = stderr
        .lines()
        .filter(|line| line.contains("still runs for"))
        .collect();
    assert_eq!(lines.len(), 1, "{stderr}");
    let line = format!("unclaimed {}: pid {pid} still runs for p t2 ", world.s());
    assert!(lines[0].starts_with(&line), "{stderr}");
}

#[test]
fn a_bad_record_is_named_by_a_listing_and_stops_an_acting_watch() {
    require_pgrep();
    let mut world = World::new("bad-record");
    world.launched();
    let launches = record::launches_dir(&world.state);
    std::fs::write(launches.join("bad.launch.json"), "not json").expect("bad record");
    let (out, rows) = world.watch(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(row(&rows, world.s())["mark"], "no_claim");
    let stderr = text(&out.stderr);
    assert!(stderr.contains("bad.launch.json"), "{stderr}");
    assert!(
        stderr.contains("refuse until the file is repaired or removed"),
        "{stderr}"
    );

    let repo = world.repo();
    let out = world.run(&["watch", "p", "--dir", &repo, "--end-dead"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    assert!(!text(&out.stderr).contains("freed"));
}

#[test]
fn a_running_session_of_a_programme_whose_claims_do_not_read_gets_no_mark() {
    use std::os::unix::fs::PermissionsExt;
    require_pgrep();
    let mut world = World::new("unread-claims");
    world.claim_aged();
    world.launched();
    let common = std::fs::canonicalize(world.root.join("alpha/.git")).expect("git dir");
    let claims = world.state.join("claims").join(repo_key(&common)).join("p");
    let chmod = |mode| {
        std::fs::set_permissions(&claims, std::fs::Permissions::from_mode(mode)).expect("chmod");
    };
    chmod(0o000);
    let out = world.run(&["watch", "--all", "--end-dead"]);
    chmod(0o700);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("greenlift: p: "),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(text(&out.stdout), "", "its claim is unknown, not gone");
}

impl World {
    /// `watch --all --resume` under a stderr whose reader has gone: every
    /// write to it fails with `EPIPE`.
    fn watch_unheard(&self) {
        let (reader, writer) = std::io::pipe().expect("pipe");
        drop(reader);
        let (program, out) = self.fake_claude();
        let run = self
            .command(&["watch", "--all", "--json", "--resume"])
            .env("GREENLIFT_LAUNCHER", &program)
            .env("FAKE_OUT", &out)
            .stderr(writer)
            .output()
            .expect("greenlift runs");
        // A run that ended early would never have reached the line.
        assert!(run.status.success(), "{:?}", run.status);
    }

    /// What `watch --all --resume` says on stderr.
    fn watch_said(&self) -> String {
        let (out, _) = self.watch_all(&["--resume"], None);
        text(&out.stderr)
    }

    fn stop_all(&self) {
        let orchestrator = self.state.join("orchestrator");
        std::fs::create_dir_all(&orchestrator).expect("dir");
        std::fs::write(orchestrator.join("stop.json"), "{not json").expect("stop");
    }
}

#[test]
fn a_held_dead_driver_line_lost_to_a_gone_reader_is_said_by_the_next_watch() {
    require_pgrep();
    let world = World::new("stopped-unheard");
    world.claim_aged();
    world.register_in(World::gone_pid(), world.s(), &world.root.join("alpha"));
    world.transcript(3600);
    world.stop_all();
    let line = "skipped 1 dead driver(s): orchestrator stopped";

    world.watch_unheard();
    let said = world.watch_said();
    assert!(said.contains(line), "{said}");
    let said = world.watch_said();
    assert!(!said.contains(line), "{said}");
}

#[test]
fn a_would_line_lost_to_a_gone_reader_is_not_marked_and_the_marked_one_is_kept() {
    require_pgrep();
    let world = World::new("would-unheard");
    let root = |session: &str| {
        let gone = World::gone_pid();
        world.register_in(gone, session, &world.root.join("alpha"));
        world.state_line(session, "working", gone, "sdk-cli");
    };
    let line = |session: &str| format!("would resume root {session}");
    let marked =
        || std::fs::read_to_string(world.watch_dir().join("roots/would.txt")).expect("would.txt");
    let second = session_id("would-unheard-second");
    world.stop_all();
    root(world.s());
    let said = world.watch_said();
    assert!(said.contains(&line(world.s())), "{said}");

    root(&second);
    world.watch_unheard();
    assert_eq!(marked(), line(world.s()));

    let said = world.watch_said();
    assert!(said.contains(&line(&second)), "{said}");
    assert!(!said.contains(&line(world.s())), "{said}");
    assert!(marked().contains(&line(&second)), "{}", marked());
    assert!(marked().contains(&line(world.s())), "{}", marked());
    let said = world.watch_said();
    assert!(!said.contains("would resume"), "{said}");
}
