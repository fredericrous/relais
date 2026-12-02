//! `relais programme watch` (drive-only t20): which claim sessions of a
//! programme are alive, through the real binary on a fixture repository,
//! with a scratch `RELAIS_STATE_DIR` and a scratch `CLAUDE_CONFIG_DIR`
//! holding the host registry (`sessions/<pid>.json`) and transcripts.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};
use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_relais");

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

/// Whether `pgrep` runs here and answers 1 for no match: without it every
/// row is `unknown`, which these tests do not check. Asked once: two tests
/// asking at the same moment would find each other's `pgrep`. On CI a
/// missing `pgrep` fails the test instead of skipping it.
fn pgrep_works() -> bool {
    static WORKS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let works = *WORKS.get_or_init(|| {
        Command::new("pgrep")
            .args(["-f", "--", "no-process-has-this-9f8e7d"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.code() == Some(1))
    });
    assert!(
        works || std::env::var_os("CI").is_none(),
        "CI has no working pgrep: these tests would check nothing"
    );
    works
}

struct World {
    _scratch: TempDir,
    root: PathBuf,
    state: PathBuf,
    config: PathBuf,
    /// This test's session id: tests run in parallel, and one test's
    /// `relais … --session <id>` would be another's live process.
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
            session: format!("0e1d2c3b-4a59-4687-9a1b-{:012x}", tag_number(tag)),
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
        self.command(args).output().expect("relais runs")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("RELAIS_") || name.starts_with("CLAUDE") {
                command.env_remove(&key);
            }
        }
        command
            .env("RELAIS_STATE_DIR", &self.state)
            .env("CLAUDE_CONFIG_DIR", &self.config)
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
    if !pgrep_works() {
        eprintln!("skipped: no working pgrep");
        return;
    }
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
    if !pgrep_works() {
        eprintln!("skipped: no working pgrep");
        return;
    }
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
    if !pgrep_works() {
        eprintln!("skipped: no working pgrep");
        return;
    }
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
    if !pgrep_works() {
        eprintln!("skipped: no working pgrep");
        return;
    }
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
    if !pgrep_works() {
        eprintln!("skipped: no working pgrep");
        return;
    }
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
        format!("{}\tdriver\tdead\t-\tt2\n", world.s())
    );
}

#[test]
fn a_busy_lock_marks_the_dead_session_ended_and_says_so() {
    if !pgrep_works() {
        eprintln!("skipped: no working pgrep");
        return;
    }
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
    if !pgrep_works() {
        eprintln!("skipped: no working pgrep");
        return;
    }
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
        .expect("relais runs");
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

/// A number from a test's tag, for its session id.
fn tag_number(tag: &str) -> u64 {
    tag.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    }) & 0xffff_ffff_ffff
}
