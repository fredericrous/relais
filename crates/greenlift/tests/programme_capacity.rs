//! `greenlift programme capacity`: the host's slot cap plus the headroom less
//! the live claims of every programme, through the real
//! binary on a fixture repository. Every run pins `GREENLIFT_STATE_DIR`,
//! `GREENLIFT_CONFIG_DIR`, `GREENGATE_HOST_SLOTS` and `GREENHARNESS_SLOT_DIR`
//! to scratch values; a held slot is a real lease the test process takes
//! in that directory and keeps until the child has answered.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{PoisonError, RwLock};

use greenharness_slots::{Holder, Lease, Machine, Poll, Sizing, Waiter};
use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};
use greenlift_programme::programme::claim::repo_key;
use greenlift_programme::programme::launch::record;
use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "# Demo\n\n## Destination\n\nShip it.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\nNone.\n\n## Not yet specified\n\nNone.\n\n## Out of scope\n\nNone.\n";

/// Held for reading while a test starts a child, for writing while a test
/// takes a slot.
///
/// From its fork to its exec a child holds a copy of every descriptor of this
/// process. A copy of the slots crate's `admission` flock, made while another
/// test polls, outlives that poll, and the next poll finds the lock busy.
static CHILD_STARTS: RwLock<()> = RwLock::new(());

/// Starts `command`. Every child of this file starts here: `spawn` returns
/// once the child has exec'd, so no copied descriptor outlives the guard.
#[track_caller]
fn start(command: &mut Command) -> Child {
    let _starting = CHILD_STARTS.read().unwrap_or_else(PoisonError::into_inner);
    match command.spawn() {
        Ok(child) => child,
        Err(error) => panic!("{:?} did not start: {error}", command.get_program()),
    }
}

/// Runs `command` to its end and captures what it prints.
#[track_caller]
fn output(command: &mut Command) -> Output {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    start(command).wait_with_output().expect("the child ends")
}

fn git(dir: &Path, args: &[&str]) {
    let mut command = git_command(dir);
    command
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
        .args(args);
    let out = output(&mut command);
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
    cap: String,
}

impl World {
    fn new(tag: &str) -> Self {
        let scratch = short_temp_dir(&format!("cap-{tag}"));
        let root = scratch.to_path_buf();
        for sub in ["state", "config"] {
            std::fs::create_dir_all(root.join(sub)).expect("scratch dir");
        }
        let repo = root.join("alpha");
        let dir = repo.join("docs/programmes/p");
        std::fs::create_dir_all(&dir).expect("programme dir");
        git(&repo, &["init", "-q"]);
        std::fs::write(dir.join("map.md"), MAP).expect("map");
        for (id, status, name) in [
            ("t1", "closed", "First"),
            ("t2", "open", "Second"),
            ("t3", "open", "Third"),
            ("t4", "open", "Fourth"),
        ] {
            std::fs::write(dir.join(format!("{id}.md")), ticket(status, name)).expect("ticket");
        }
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        Self {
            _scratch: scratch,
            root,
            cap: "3".to_string(),
        }
    }

    fn programme_dir(&self) -> PathBuf {
        self.root.join("alpha/docs/programmes/p")
    }

    /// The slot directory the child reads: not created here, so the slots
    /// crate makes it private (0700) on its first read.
    fn slots(&self) -> PathBuf {
        self.root.join("slots")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_")
                || name.starts_with("CLAUDE")
                || name.starts_with("GREENGATE_")
                || name.starts_with("GREENHARNESS_")
            {
                command.env_remove(&key);
            }
        }
        // Never the person's herdr: a test launch opened viewer panes in it.
        command.env("GREENLIFT_HERDR", "off");
        command
            .env("GREENLIFT_STATE_DIR", self.root.join("state"))
            .env("GREENLIFT_CONFIG_DIR", self.root.join("config"))
            .env("GREENGATE_HOST_SLOTS", &self.cap)
            .env("GREENHARNESS_SLOT_DIR", self.slots())
            .arg("programme")
            .args(args);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        output(&mut self.command(args))
    }

    fn capacity(&self, extra: &[&str]) -> Output {
        let dir = self.programme_dir();
        let mut args = vec!["capacity", "--dir", dir.to_str().expect("utf8")];
        args.extend_from_slice(extra);
        self.run(&args)
    }

    fn capacity_json(&self) -> (Value, String) {
        let out = self.capacity(&["--json"]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let answer = serde_json::from_slice(&out.stdout).expect("stdout alone is the JSON object");
        (answer, text(&out.stderr))
    }

    fn claim(&self, id: &str, session: &str) {
        self.claim_in("p", id, session);
    }

    fn claim_in(&self, slug: &str, id: &str, session: &str) {
        let repo = self.root.join("alpha");
        let out = self.run(&[
            "claim",
            slug,
            id,
            "--dir",
            repo.to_str().expect("utf8"),
            "--session",
            session,
        ]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    }

    /// A slot of `dir`, held by this process under `session` until the
    /// lease drops.
    fn lease_in(&self, dir: &Path, session: &str) -> Lease {
        let holder = Holder {
            pid: std::process::id(),
            tool: "test".to_string(),
            repo: self.root.display().to_string(),
            command: "cargo test".to_string(),
            session: session.to_string(),
            started_ms: greenharness_slots::now_ms(),
            jobs: None,
        };
        let _no_child_starts = CHILD_STARTS.write().unwrap_or_else(PoisonError::into_inner);
        let mut waiter = Waiter::new_in_on(dir, Sizing::Fixed(3), 1, holder, Machine { cores: 6 })
            .expect("join the queue");
        match waiter.poll().expect("poll") {
            Poll::Granted(lease) => lease,
            Poll::Waiting(queue) => panic!(
                "a fixed sizing with a free slot admits: {queue:?} \
                 (`waiting: 0` means the admission lock was busy: see CHILD_STARTS)"
            ),
        }
    }

    fn lease(&self, session: &str) -> Lease {
        self.lease_in(&self.slots(), session)
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn pool(answer: &Value) -> &Value {
    &answer["pools"][0]
}

#[test]
fn no_holders_gives_the_whole_cap() {
    let world = World::new("empty");
    let out = world.capacity(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "5\n");
    let said = text(&out.stderr);
    assert!(
        said.contains("greenlift: laptop: cap 3, 0 in flight, 0 held by others, 0 waiting\n"),
        "{said}"
    );
    assert!(
        said.contains("greenlift: host: 0 sessions of 5 (3 slots + 2): 5 free"),
        "{said}"
    );
    let (answer, stderr) = world.capacity_json();
    assert_eq!(stderr, "", "--json keeps stderr empty with a pool");
    assert_eq!(answer["free"], 5);
    assert_eq!(
        answer["host"],
        serde_json::json!({"cap": 5, "sessions": 0, "headroom": 2, "free": 5})
    );
    assert_eq!(answer["load_shut"], Value::Null);
    assert_eq!(answer["held_by_driver"], 0);
    assert_eq!(answer["fallback"], Value::Null);
    assert_eq!(pool(&answer)["kind"], "laptop");
    assert_eq!(pool(&answer)["cap"], 3);
    assert_eq!(pool(&answer)["held_by_others"], 0);
    assert_eq!(pool(&answer)["waiting"], 0);
    assert_eq!(pool(&answer)["free"], 5);
    let source = pool(&answer)["source"].as_str().expect("source");
    assert!(source.starts_with("greenharness-slots "), "{source}");
}

#[test]
fn a_host_cap_other_than_3_gives_its_own_number() {
    let mut world = World::new("cap4");
    world.cap = "4".to_string();
    let out = world.capacity(&[]);
    assert_eq!(text(&out.stdout), "6\n", "{}", text(&out.stderr));
    let (answer, _) = world.capacity_json();
    assert_eq!(pool(&answer)["cap"], 4);
}

#[test]
fn a_holder_of_another_session_is_reported_and_not_subtracted() {
    let world = World::new("other");
    let _lease = world.lease("sess-other");
    let (answer, _) = world.capacity_json();
    assert_eq!(answer["free"], 5);
    assert_eq!(pool(&answer)["held_by_driver"], 0);
    assert_eq!(pool(&answer)["held_by_others"], 1);
}

#[test]
fn a_holder_of_a_ticket_session_is_not_counted_twice() {
    let world = World::new("own");
    world.claim("t2", "sess-ticket");
    let _lease = world.lease("sess-ticket");
    let (answer, _) = world.capacity_json();
    assert_eq!(answer["free"], 4);
    assert_eq!(pool(&answer)["held_by_driver"], 1);
    assert_eq!(pool(&answer)["held_by_others"], 0);
    // A second slot of the same session is beyond its one claim.
    let _second = world.lease("sess-ticket");
    let (answer, _) = world.capacity_json();
    assert_eq!(answer["free"], 4);
    assert_eq!(pool(&answer)["held_by_others"], 1);
}

#[test]
fn no_slot_manager_falls_back_to_one() {
    let mut world = World::new("off");
    world.cap = "0".to_string();
    let out = world.capacity(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "1\n");
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("greenlift: no host slots (GREENGATE_HOST_SLOTS=0 turns them off)\n")
            && stderr.contains("greenlift: host: 0 sessions of 1 (no slot manager): 1 free"),
        "{stderr}"
    );
    assert!(
        stderr.contains("set GREENGATE_HOST_SLOTS=<n> to size the host"),
        "{stderr}"
    );
    world.claim("t2", "sess-ticket");
    let (answer, stderr) = world.capacity_json();
    assert_eq!(answer["free"], 0);
    assert_eq!(answer["held_by_driver"], 1);
    assert_eq!(answer["pools"], Value::Array(Vec::new()));
    assert_eq!(answer["fallback"], "GREENGATE_HOST_SLOTS=0 turns them off");
    assert!(
        stderr.contains("no host slots"),
        "the fallback is said with --json too: {stderr}"
    );

    // A slot directory that is a file is no slot manager either.
    world.cap = "3".to_string();
    std::fs::write(world.slots(), "not a directory").expect("a file");
    let (answer, stderr) = world.capacity_json();
    assert_eq!(answer["free"], 0);
    assert!(answer["fallback"].is_string(), "{answer}");
    assert!(
        !stderr.contains("size the host"),
        "the sizing is on: {stderr}"
    );
}

#[test]
fn shared_host_slots_is_honoured() {
    let world = World::new("shared");
    let shared = world.root.join("shared-slots");
    std::fs::write(
        world.root.join("config/machine.toml"),
        format!(
            "schema_version = 1\n\n[resources]\nshared_host_slots = \"{}\"\n",
            shared.display()
        ),
    )
    .expect("machine.toml");
    let _lease = world.lease_in(&shared, "sess-other");
    let (answer, _) = world.capacity_json();
    assert_eq!(pool(&answer)["held_by_others"], 1);
    assert_eq!(
        pool(&answer)["source"],
        format!("greenharness-slots {}", shared.display())
    );
    std::fs::write(
        world.root.join("config/machine.toml"),
        "schema_version = 1\n\n[resources]\nshared_host_slots = \"off\"\n",
    )
    .expect("machine.toml");
    let (answer, _) = world.capacity_json();
    assert_eq!(answer["free"], 1);
    assert_eq!(
        answer["fallback"],
        "shared_host_slots = \"off\" in machine.toml"
    );
    // An invalid machine.toml reads as the defaults and says so, --json too.
    std::fs::write(world.root.join("config/machine.toml"), "not toml [").expect("machine.toml");
    let (answer, stderr) = world.capacity_json();
    assert_eq!(answer["free"], 5, "the default directory holds no lease");
    assert!(
        stderr.contains("machine.toml") && stderr.contains("reading the default host slots"),
        "{stderr}"
    );
    // No config directory at all (no override, no HOME): the defaults, and
    // a warning that says so rather than silence.
    let dir = world.programme_dir();
    let out = output(
        world
            .command(&["capacity", "--dir", dir.to_str().expect("utf8"), "--json"])
            .env_remove("GREENLIFT_CONFIG_DIR")
            .env_remove("HOME")
            // git reads the programme's tickets; without HOME a global config's
            // `~/…` paths cannot expand, so keep it to the repository's own.
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1"),
    );
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let answer: Value =
        serde_json::from_slice(&out.stdout).expect("stdout alone is the JSON object");
    assert_eq!(answer["free"], 5, "the default directory holds no lease");
    assert!(
        stderr.contains("machine.toml") && stderr.contains("reading the default host slots"),
        "{stderr}"
    );
}

#[test]
fn a_claim_on_a_closed_or_unknown_id_takes_a_place_and_is_not_in_flight() {
    let world = World::new("closed");
    world.claim("t3", "sess-a");
    world.claim("t4", "sess-b");
    let dir = world.programme_dir();
    std::fs::write(dir.join("t3.md"), ticket("closed", "Third")).expect("close t3");
    std::fs::remove_file(dir.join("t4.md")).expect("drop t4");
    git(&world.root.join("alpha"), &["add", "-A"]);
    git(&world.root.join("alpha"), &["commit", "-q", "-m", "close"]);
    let (answer, _) = world.capacity_json();
    assert_eq!(
        answer["free"], 3,
        "two live claims count, open or not: {answer}"
    );
    assert_eq!(answer["held_by_driver"], 0);
}

#[test]
fn every_programmes_claims_count_once_against_one_cap() {
    let world = World::new("host");
    let other = world.add_programme("q", "");
    world.claim("t2", "sess-a");
    world.claim_in("q", "t1", "sess-b");
    for answer in [world.capacity_json().0, world.json_in(&other)] {
        assert_eq!(answer["host"]["sessions"], 2, "{answer}");
        assert_eq!(answer["free"], 3, "{answer}");
        assert_eq!(answer["held_by_driver"], 1, "{answer}");
    }
    // A session with a tombstone is over, though its claim file is still there.
    let ended = world.root.join("state/claims/ended");
    std::fs::create_dir_all(&ended).expect("ended");
    std::fs::write(ended.join("sess-b"), "1").expect("tombstone");
    let (answer, _) = world.capacity_json();
    assert_eq!(answer["host"]["sessions"], 1, "{answer}");
    assert_eq!(answer["free"], 4, "{answer}");
}

#[test]
fn another_programmes_unreadable_claims_are_an_error() {
    let world = World::new("blind");
    world.add_programme("q", "");
    world.claim_in("q", "t1", "sess-b");
    let claims = claims_dir(&world.root.join("state"), "q");
    let repository = claims.parent().expect("repository").to_path_buf();
    // 0o600 on the repository lists its programmes and examines none.
    for (dir, mode) in [(&claims, 0o000), (&repository, 0o600)] {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).expect("chmod");
        let out = world.capacity(&["--json"]);
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).expect("chmod back");
        assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn the_headroom_is_the_environment_else_machine_toml_else_2() {
    let world = World::new("headroom");
    std::fs::write(
        world.root.join("config/machine.toml"),
        "schema_version = 1\n\n[drive]\nsession_headroom = 4\n",
    )
    .expect("machine.toml");
    let (answer, _) = world.capacity_json();
    assert_eq!(answer["host"]["headroom"], 4, "{answer}");
    assert_eq!(answer["free"], 7, "{answer}");
    let dir = world.programme_dir();
    let ask = |headroom_text: &str| {
        let out = output(
            world
                .command(&["capacity", "--dir", dir.to_str().expect("utf8"), "--json"])
                .env("GREENLIFT_DRIVE_SESSION_HEADROOM", headroom_text),
        );
        let answer: Value = serde_json::from_slice(&out.stdout).expect("JSON");
        (answer, text(&out.stderr))
    };
    let (answer, stderr) = ask("0");
    assert_eq!(answer["free"], 3, "{answer}");
    assert_eq!(stderr, "");
    let (answer, stderr) = ask("lots");
    assert_eq!(answer["free"], 7, "{answer}");
    assert!(
        stderr.contains("GREENLIFT_DRIVE_SESSION_HEADROOM=\"lots\" ignored: not a whole number"),
        "{stderr}"
    );
}

fn claims_dir(state: &Path, slug: &str) -> PathBuf {
    let claims = state.join("claims");
    for entry in std::fs::read_dir(&claims).expect("claims") {
        let candidate = entry.expect("entry").path().join(slug);
        if candidate.is_dir() {
            return candidate;
        }
    }
    panic!("no claims directory for {slug} under {}", claims.display());
}

#[test]
fn errors_and_json_contract() {
    let world = World::new("errors");
    // Not a programme directory: exit 2 with the loader's line.
    let out = world.run(&["capacity", "--dir", world.root.to_str().expect("utf8")]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr)
            .contains("is not a programme directory: expected <repository>/docs/programmes/<slug>"),
        "{}",
        text(&out.stderr)
    );
    assert!(out.stdout.is_empty());

    // Every key, always.
    let (answer, _) = world.capacity_json();
    let mut keys: Vec<&str> = answer
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "cushion",
            "demand",
            "fallback",
            "free",
            "held_by_driver",
            "host",
            "load_gate",
            "load_shut",
            "pools",
            "priority",
            "yielded_to"
        ]
    );
    let mut pool_keys: Vec<&str> = pool(&answer)
        .as_object()
        .expect("pool")
        .keys()
        .map(String::as_str)
        .collect();
    pool_keys.sort_unstable();
    assert_eq!(
        pool_keys,
        [
            "cap",
            "free",
            "held_by_driver",
            "held_by_others",
            "kind",
            "source",
            "waiting"
        ]
    );

    // A closed stdout is not an error.
    let (reader, writer) = std::io::pipe().expect("pipe");
    drop(reader);
    let dir = world.programme_dir();
    let mut command = world.command(&["capacity", "--dir", dir.to_str().expect("utf8")]);
    command.stdout(Stdio::from(writer)).stderr(Stdio::null());
    let status = start(&mut command).wait().expect("the child ends");
    assert_eq!(status.code(), Some(0));

    // Unreadable claims: exit 1.
    world.claim("t2", "sess-ticket");
    let claims = claims_dir(&world.root.join("state"), "p");
    std::fs::set_permissions(&claims, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    let out = world.capacity(&["--json"]);
    std::fs::set_permissions(&claims, std::fs::Permissions::from_mode(0o700)).expect("chmod back");
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("programme claims"),
        "{}",
        text(&out.stderr)
    );
    assert!(out.stdout.is_empty());
}

impl World {
    /// A second programme of the repository with `front_matter` on its map
    /// and one open ticket, committed.
    fn add_programme(&self, slug: &str, front_matter: &str) -> PathBuf {
        let repo = self.root.join("alpha");
        let dir = repo.join("docs/programmes").join(slug);
        std::fs::create_dir_all(&dir).expect("programme dir");
        std::fs::write(dir.join("map.md"), format!("{front_matter}{MAP}")).expect("map");
        std::fs::write(dir.join("t1.md"), ticket("open", "Only")).expect("ticket");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", slug]);
        dir
    }

    fn capacity_in(&self, dir: &Path, extra: &[&str]) -> Output {
        let mut args = vec!["capacity", "--dir", dir.to_str().expect("utf8")];
        args.extend_from_slice(extra);
        self.run(&args)
    }

    fn json_in(&self, dir: &Path) -> Value {
        let out = self.capacity_in(dir, &["--json"]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        serde_json::from_slice(&out.stdout).expect("stdout alone is the JSON object")
    }

    fn wants_dir(&self) -> PathBuf {
        self.root.join("state/programme-wants")
    }

    fn want_files(&self) -> Vec<PathBuf> {
        match std::fs::read_dir(self.wants_dir()) {
            Ok(entries) => entries.map(|entry| entry.expect("entry").path()).collect(),
            Err(_) => Vec::new(),
        }
    }
}

const STANDING: &str = "+++\nstatus = \"standing\"\n+++\n";

#[test]
fn a_ticket_maps_ready_count_is_demand_for_a_standing_map() {
    let mut world = World::new("want");
    world.cap = "4".to_string();
    let standing = world.add_programme("f", STANDING);
    let out = world.capacity(&["--ready", "3", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let answer: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(answer["free"], 6, "a ticket map takes the host first");
    assert_eq!(answer["priority"], "ticket");
    assert_eq!(answer["demand"], 0);
    assert_eq!(answer["cushion"], 0);
    assert_eq!(answer["yielded_to"], serde_json::json!([]));
    let files = world.want_files();
    assert_eq!(files.len(), 1, "{files:?}");
    let record: Value =
        serde_json::from_str(&std::fs::read_to_string(&files[0]).expect("record")).expect("json");
    assert_eq!(record["slug"], "p");
    assert_eq!(record["ready"], 3);

    let answer = world.json_in(&standing);
    assert_eq!(answer["priority"], "standing");
    assert_eq!(answer["demand"], 3);
    assert_eq!(answer["cushion"], 1);
    assert_eq!(answer["yielded_to"], serde_json::json!(["p"]));
    assert_eq!(answer["free"], 3);
    assert_eq!(answer["host"]["free"], 6);
    let out = world.capacity_in(&standing, &[]);
    assert!(
        text(&out.stderr).contains("greenlift: 3 places left for ticket demand (p)"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_bumped_ask_on_a_standing_map_gets_the_host_and_records_nothing() {
    let mut world = World::new("bumped");
    world.cap = "4".to_string();
    let standing = world.add_programme("f", STANDING);
    // A ticket map's demand: the plain standing answer yields to it.
    let out = world.capacity(&["--ready", "3", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(world.json_in(&standing)["free"], 3);
    let before = world.want_files().len();
    let out = world.capacity_in(&standing, &["--bumped", "--ready", "2", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let answer: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(answer["free"], 6, "a bumped ticket yields to no demand");
    assert_eq!(answer["priority"], "ticket");
    assert_eq!(answer["demand"], 0);
    assert_eq!(world.want_files().len(), before, "no want record written");
}

#[test]
fn a_standing_map_with_no_record_has_the_whole_host() {
    let world = World::new("nowant");
    let standing = world.add_programme("f", STANDING);
    let answer = world.json_in(&standing);
    assert_eq!(answer["free"], 5);
    assert_eq!(answer["demand"], 0);
    assert_eq!(answer["cushion"], 0);
    assert_eq!(answer["yielded_to"], serde_json::json!([]));
}

#[test]
fn ready_zero_deletes_the_record() {
    let world = World::new("zero");
    let out = world.capacity(&["--ready", "2"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(world.want_files().len(), 1);
    let out = world.capacity(&["--ready", "0"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.want_files().is_empty());
}

#[test]
fn a_map_that_is_not_runnable_writes_nothing_and_warns() {
    let world = World::new("proposed");
    for status in ["proposed", "abandoned"] {
        let dir = world.add_programme(status, &format!("+++\nstatus = \"{status}\"\n+++\n"));
        let out = world.capacity_in(&dir, &["--ready", "2"]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert!(world.want_files().is_empty(), "{status}");
        assert!(
            text(&out.stderr).contains("records no demand"),
            "{status}: {}",
            text(&out.stderr)
        );
    }
}

#[test]
fn a_standing_map_given_ready_writes_nothing_and_warns() {
    let world = World::new("standing-ready");
    let standing = world.add_programme("f", STANDING);
    let out = world.capacity_in(&standing, &["--ready", "2"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(world.want_files().is_empty());
    assert!(
        text(&out.stderr).contains("is standing and records no demand; omit --ready"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn an_approved_or_legacy_map_writes_and_a_done_map_does_not() {
    let world = World::new("statuses");
    let approved = world.add_programme(
        "ap",
        "+++\nstatus = \"approved\"\napproved = \"2026-12-06\"\n+++\n",
    );
    let done = world.add_programme(
        "dn",
        "+++\nstatus = \"done\"\napproved = \"2026-12-06\"\n+++\n",
    );
    world.capacity(&["--ready", "1"]);
    world.capacity_in(&approved, &["--ready", "1"]);
    assert_eq!(world.want_files().len(), 2);
    let out = world.capacity_in(&done, &["--ready", "1"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(world.want_files().len(), 2);
}

#[test]
fn a_read_only_want_directory_still_answers() {
    let world = World::new("readonly");
    std::fs::create_dir_all(world.wants_dir()).expect("dir");
    std::fs::set_permissions(world.wants_dir(), std::fs::Permissions::from_mode(0o500))
        .expect("chmod");
    if std::fs::write(world.wants_dir().join("probe"), "x").is_ok() {
        return; // root ignores the mode: nothing to check here
    }
    let out = world.capacity(&["--ready", "2"]);
    std::fs::set_permissions(world.wants_dir(), std::fs::Permissions::from_mode(0o700))
        .expect("chmod back");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "5\n");
    assert!(
        text(&out.stderr).contains("greenlift: warning:"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_corrupt_young_record_warns_even_with_json() {
    let world = World::new("corrupt");
    let standing = world.add_programme("f", STANDING);
    std::fs::create_dir_all(world.wants_dir()).expect("dir");
    let record = world.wants_dir().join("x-broken.json");
    std::fs::write(&record, "{").expect("record");
    let out = world.capacity_in(&standing, &["--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("unreadable want record; delete it with: rm "),
        "{stderr}"
    );
    let answer: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(answer["demand"], 1);
}

#[track_caller]
fn assert_every_line_is_headed(stderr: &str) {
    for line in stderr.lines() {
        assert!(line.starts_with("greenlift: "), "{line:?} in {stderr}");
    }
}

#[test]
fn every_line_of_a_machine_toml_parse_error_is_headed() {
    let world = World::new("headedtoml");
    std::fs::write(world.root.join("config/machine.toml"), "not toml [").expect("machine.toml");
    let out = world.capacity(&[]);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert_eq!(text(&out.stdout), "5\n");
    let warnings = stderr
        .lines()
        .filter(|line| line.starts_with("greenlift: warning: "))
        .count();
    assert!(warnings >= 2, "{stderr}");
    assert!(
        stderr.contains("reading the default host slots"),
        "{stderr}"
    );
    assert_every_line_is_headed(&stderr);
}

#[test]
fn every_line_of_an_unreadable_want_warning_is_headed() {
    let world = World::new("headedwant");
    let standing = world.add_programme("f", STANDING);
    let state = world.root.join("st\nate");
    std::fs::create_dir_all(state.join("programme-wants")).expect("dir");
    std::fs::write(state.join("programme-wants/x-broken.json"), "{").expect("record");
    let out = output(
        world
            .command(&["capacity", "--dir", standing.to_str().expect("utf8")])
            .env("GREENLIFT_STATE_DIR", &state),
    );
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("unreadable want record"), "{stderr}");
    assert_every_line_is_headed(&stderr);
}

#[test]
fn two_unread_launch_records_are_two_lines_with_one_head_each() {
    let world = World::new("headedlaunches");
    let launches = record::launches_dir(&world.root.join("state"));
    std::fs::create_dir_all(&launches).expect("dir");
    for name in ["a.launch.json", "b.launch.json"] {
        std::fs::write(launches.join(name), "{").expect("record");
    }
    let out = world.capacity(&[]);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let unread: Vec<&str> = stderr
        .lines()
        .filter(|line| line.contains("launch record not read"))
        .collect();
    assert_eq!(unread.len(), 2, "{stderr}");
    for line in unread {
        assert_eq!(line.matches("greenlift: ").count(), 1, "{stderr}");
    }
}

/// `capacity.rs` prints on stderr only through the drive's head functions.
#[test]
fn capacity_writes_stderr_only_through_the_head_functions() {
    let source = include_str!("../src/cli/programme/capacity.rs");
    for raw in ["eprintln!", "eprint!", "stderr()", " say("] {
        assert!(!source.contains(raw), "capacity.rs holds {raw}");
    }
}

/// A stub `kubectl-ate` that lists `rows` actors and a header.
fn stub_kate(world: &World, rows: &[&str]) -> PathBuf {
    let path = world.root.join("kate");
    let mut body = String::from("#!/bin/sh\necho 'Warning: no --token-file given' >&2\n");
    body.push_str(
        "echo 'ATESPACE   NAME   TEMPLATE   STATE   WORKER POD   WORKER IPS   VERSION   AGE'\n",
    );
    for row in rows {
        body.push_str(&format!("echo 'probe   {row}'\n"));
    }
    std::fs::write(&path, body).expect("stub");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    path
}

fn cluster_settings(world: &World, seats: u32) {
    std::fs::write(
        world.root.join("config/machine.toml"),
        format!("schema_version = 1\n\n[resources]\ncluster_seats = {seats}\n"),
    )
    .expect("machine.toml");
}

#[test]
fn no_cluster_cap_means_no_cluster_pool() {
    let world = World::new("nocluster");
    let (answer, _) = world.capacity_json();
    assert!(answer.get("cluster").is_none(), "{answer}");
}

#[test]
fn a_full_cluster_pool_leaves_the_laptop_slots_free() {
    let world = World::new("clusterfull");
    cluster_settings(&world, 2);
    let kate = stub_kate(
        &world,
        &[
            "tk-a   t   Running   gvisor-1   10.0.0.1   1   2m",
            "tk-b   t   Running   gvisor-2   10.0.0.2   1   2m",
            "tk-c   t   Suspended      1   9m",
        ],
    );
    let dir = world.programme_dir();
    let out = output(
        world
            .command(&["capacity", "--json", "--dir", dir.to_str().expect("utf8")])
            .env("KATE", &kate),
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let answer: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(answer["cluster"]["cap"], 2);
    assert_eq!(answer["cluster"]["running"], 2);
    assert_eq!(answer["cluster"]["free"], 0);
    // The laptop pool is its own: cap 3 plus the 2 session places, nothing held.
    assert_eq!(answer["free"], 5);
}

#[test]
fn a_full_laptop_leaves_the_cluster_seats_free() {
    let world = World::new("laptopfull");
    cluster_settings(&world, 2);
    let kate = stub_kate(
        &world,
        &["tk-a   t   Running   gvisor-1   10.0.0.1   1   2m"],
    );
    let _held: Vec<Lease> = (0..3).map(|n| world.lease(&format!("other-{n}"))).collect();
    let dir = world.programme_dir();
    let out = output(
        world
            .command(&["capacity", "--json", "--dir", dir.to_str().expect("utf8")])
            .env("KATE", &kate),
    );
    let answer: Value = serde_json::from_slice(&out.stdout).expect("json");
    // Three laptop slots are held by others; the cluster's seats are counted apart
    // (the answer's `free` also counts the session places, so it is not asserted).
    assert_eq!(answer["pools"][0]["held_by_others"], 3, "{answer}");
    assert_eq!(answer["cluster"]["free"], 1, "{answer}");
}

#[test]
fn a_cluster_that_cannot_be_listed_has_no_free_seat() {
    let world = World::new("clusterdown");
    cluster_settings(&world, 4);
    let dir = world.programme_dir();
    let out = output(
        world
            .command(&["capacity", "--json", "--dir", dir.to_str().expect("utf8")])
            .env("KATE", world.root.join("absent")),
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let answer: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(answer["cluster"]["free"], 0);
    assert!(answer["cluster"]["unread"].is_string(), "{answer}");
    assert!(
        text(&out.stderr).contains("actors unread"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(answer["free"], 5);
}

#[test]
fn a_failing_lister_names_its_last_stderr_line() {
    let world = World::new("clusterboom");
    cluster_settings(&world, 4);
    let kate = world.root.join("boom");
    std::fs::write(
        &kate,
        "#!/bin/sh\necho 'Warning: x' >&2\necho boom >&2\nexit 1\n",
    )
    .expect("stub");
    std::fs::set_permissions(&kate, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let dir = world.programme_dir();
    let out = output(
        world
            .command(&["capacity", "--json", "--dir", dir.to_str().expect("utf8")])
            .env("KATE", &kate),
    );
    let answer: Value = serde_json::from_slice(&out.stdout).expect("json");
    let unread = answer["cluster"]["unread"].as_str().expect("unread");
    assert!(
        unread.ends_with("boom") && !unread.contains("Warning:"),
        "{unread}"
    );
}

/// A launch record of ticket `t2` of the fixture's programme, held by
/// `session`'s claim, with no report and no exit status.
fn cluster_record(world: &World, session: &str, cluster: bool) {
    let common = std::fs::canonicalize(world.root.join("alpha/.git")).expect("git dir");
    let launches = record::launches_dir(&world.root.join("state"));
    record::write(
        &launches,
        &record::LaunchRecord {
            version: record::RECORD_VERSION,
            repo: "alpha".into(),
            repo_key: repo_key(&common),
            slug: "p".into(),
            ticket: "t2".into(),
            session: session.into(),
            driver: "d".into(),
            pid: None,
            started: None,
            launcher_pid: None,
            launched_at: 1,
            launched_at_ms: None,
            actor: true,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster,
            charged: Vec::new(),
            by_tick: false,
        },
    )
    .expect("record");
}

const ACTOR: &str = "0a1b2c3d-0000-4000-8000-00000000cafe";

#[test]
fn a_cluster_claim_is_left_out_of_the_host_count_and_a_local_actor_is_not() {
    let world = World::new("clustercount");
    world.claim("t2", ACTOR);
    cluster_record(&world, ACTOR, false);
    assert_eq!(world.capacity_json().0["host"]["sessions"], 1);
    cluster_record(&world, ACTOR, true);
    assert_eq!(world.capacity_json().0["host"]["sessions"], 0);
}

#[test]
fn a_live_cluster_record_takes_a_seat_with_no_actor_listed() {
    let world = World::new("clusterseat");
    cluster_settings(&world, 1);
    let kate = stub_kate(&world, &[]);
    world.claim("t2", ACTOR);
    cluster_record(&world, ACTOR, true);
    let dir = world.programme_dir();
    let out = output(
        world
            .command(&["capacity", "--json", "--dir", dir.to_str().expect("utf8")])
            .env("KATE", &kate),
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let answer: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(answer["cluster"]["running"], 1, "{answer}");
    assert_eq!(answer["cluster"]["free"], 0, "{answer}");
}

#[test]
fn no_cluster_runs_no_lister_and_prints_no_cluster_object() {
    let world = World::new("skipcluster");
    cluster_settings(&world, 2);
    let ran = world.root.join("lister-ran");
    let kate = world.root.join("kate");
    std::fs::write(&kate, format!("#!/bin/sh\ntouch '{}'\n", ran.display())).expect("stub");
    std::fs::set_permissions(&kate, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let dir = world.programme_dir();
    let out = output(
        world
            .command(&[
                "capacity",
                "--no-cluster",
                "--json",
                "--dir",
                dir.to_str().expect("utf8"),
            ])
            .env("KATE", &kate),
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let answer: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert!(answer.get("cluster").is_none(), "{answer}");
    assert!(!ran.exists());
}

/// Three leases in a row in one directory, 20 times, while other threads
/// start children: a copied `admission` lock would fail one of the polls.
#[test]
fn slots_are_granted_in_a_row_while_children_start() {
    let world = World::new("forks");
    let taken = AtomicBool::new(false);
    std::thread::scope(|scope| {
        // The threads stop when this closure ends, a panic included.
        let _stop = StopOnDrop(&taken);
        for _ in 0..4 {
            scope.spawn(|| {
                while !taken.load(Ordering::Relaxed) {
                    output(&mut Command::new("true"));
                }
            });
        }
        for round in 0..20 {
            let dir = world.root.join(format!("slots-{round}"));
            // `lease_in` panics on a poll that is not granted.
            let _held: Vec<Lease> = (0..3).map(|_| world.lease_in(&dir, "sess-other")).collect();
        }
    });
}

struct StopOnDrop<'a>(&'a AtomicBool);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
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

    fn end(&mut self) {
        let _ = self.0.kill(); // the test's own sleep
        let _ = self.0.wait(); // reaping only
    }
}

impl Drop for Sleeper {
    fn drop(&mut self) {
        self.end();
    }
}

/// A local launch record of [`ACTOR`] on the closed ticket `t1`, its session
/// process `pid` with no start token.
fn running_record(world: &World, pid: u32) -> record::LaunchRecord {
    let common = std::fs::canonicalize(world.root.join("alpha/.git")).expect("git dir");
    let launched_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    record::LaunchRecord {
        version: record::RECORD_VERSION,
        repo: "alpha".into(),
        repo_key: repo_key(&common),
        slug: "p".into(),
        ticket: "t1".into(),
        session: ACTOR.into(),
        driver: "d".into(),
        pid: Some(pid),
        started: None,
        launcher_pid: None,
        launched_at: i64::try_from(launched_at).expect("fits"),
        launched_at_ms: None,
        actor: false,
        resume: None,
        heartbeat: None,
        claimed_at: None,
        cluster: false,
        charged: Vec::new(),
        by_tick: false,
    }
}

#[test]
fn a_running_session_without_a_claim_takes_a_host_place_until_it_ends() {
    let world = World::new("unclaimed");
    let mut child = Sleeper::start();
    let launches = record::launches_dir(&world.root.join("state"));
    let exit = record::exit_path(&launches, ACTOR);
    let local = running_record(&world, child.0.id());
    let in_cluster = record::LaunchRecord {
        cluster: true,
        ..local.clone()
    };
    let sessions = || world.capacity_json().0["host"]["sessions"].clone();
    record::write(&launches, &in_cluster).expect("record");
    std::fs::write(&exit, "").expect("empty exit");
    assert_eq!(sessions(), 0, "a cluster actor");
    record::write(&launches, &local).expect("record");
    assert_eq!(sessions(), 1, "its ticket is closed and nothing claims it");
    world.claim("t2", ACTOR);
    assert_eq!(sessions(), 1, "counted through its claim, once");
    std::fs::remove_dir_all(world.root.join("state/claims")).expect("drop the claim");
    std::fs::write(&exit, "0\n").expect("exit status");
    assert_eq!(sessions(), 0, "it wrote its exit status");
    std::fs::write(&exit, "").expect("empty exit");
    assert_eq!(sessions(), 1);
    child.end();
    assert_eq!(sessions(), 0, "its process is gone");
}
