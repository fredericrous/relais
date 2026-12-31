//! `greenlift programme claim|release|next` (SPEC §31): the claim store through
//! the real binary and, for the races, through the library with one lock
//! opened per thread. Every run uses a scratch `GREENLIFT_STATE_DIR`; nothing
//! here touches the real state directory.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Barrier};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};
use greenlift_programme::programme::claim::{self, ClaimKey, Store};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "# Demo

## Destination

Ship it.

## Notes

None.

## Decisions so far

None.

## Not yet specified

None.

## Out of scope

None.
";

fn ticket(mode: &str, due: Option<&str>, name: &str) -> String {
    let due = due.map_or(String::new(), |d| format!("due = \"{d}\"\n"));
    format!(
        "+++\ntype = \"task\"\nmode = \"{mode}\"\nstatus = \"open\"\nblocked_by = []\n{due}+++\n# {name}\n\n## Question\n\nWhich?\n"
    )
}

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

struct World {
    _scratch: TempDir,
    root: PathBuf,
    state: PathBuf,
}

impl World {
    /// `<root>/alpha` and `<root>/beta` are repositories; the programmes
    /// are added with [`World::programme`].
    fn new(tag: &str) -> Self {
        let scratch = short_temp_dir(&format!("claims-{tag}"));
        let root = scratch.to_path_buf();
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        for repo in ["alpha", "beta"] {
            std::fs::create_dir_all(root.join(repo)).expect("repo dir");
            git(&root.join(repo), &["init", "-q"]);
            git(
                &root.join(repo),
                &["commit", "-q", "--allow-empty", "-m", "init"],
            );
        }
        Self {
            _scratch: scratch,
            root,
            state,
        }
    }

    fn programme(&self, repo: &str, slug: &str, tickets: &[(&str, &str, Option<&str>)]) {
        let dir = self.root.join(repo).join("docs/programmes").join(slug);
        std::fs::create_dir_all(&dir).expect("programme dir");
        std::fs::write(dir.join("map.md"), MAP).expect("map");
        for (id, mode, due) in tickets {
            std::fs::write(dir.join(format!("{id}.md")), ticket(mode, *due, id)).expect("ticket");
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_") || name == "CLAUDE_CODE_SESSION_ID" {
                command.env_remove(&key);
            }
        }
        // Never the person's herdr: a test launch opened viewer panes in it.
        command.env("GREENLIFT_HERDR", "off");
        command
            .env("GREENLIFT_STATE_DIR", &self.state)
            .arg("programme")
            .args(args);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("greenlift runs")
    }

    fn next(&self, session: &str, extra: &[&str]) -> Output {
        let root = self.root.to_str().expect("utf8");
        let mut args = vec!["next", "--root", root, "--session", session];
        args.extend_from_slice(extra);
        self.run(&args)
    }

    fn claim(&self, repo: &str, slug: &str, id: &str, session: &str) -> Output {
        let dir = self.root.join(repo);
        self.run(&[
            "claim",
            slug,
            id,
            "--dir",
            dir.to_str().expect("utf8"),
            "--session",
            session,
        ])
    }

    /// A claim as a drive pass makes it: the pass sets `GREENLIFT_DRIVE_PASS`.
    fn pass_claim(&self, repo: &str, slug: &str, id: &str, session: &str) -> Output {
        let dir = self.root.join(repo);
        self.command(&[
            "claim",
            slug,
            id,
            "--dir",
            dir.to_str().expect("utf8"),
            "--session",
            session,
        ])
        .env("GREENLIFT_DRIVE_PASS", "1")
        .output()
        .expect("greenlift runs")
    }
}

impl World {
    fn claim_key(&self, repo: &str, slug: &str) -> ClaimKey {
        let dir = self.root.join(repo);
        let common = greenlift_programme::programme::load::git_common_dir(
            &greenlift_programme::programme::gitgate::Gate::new(1),
            &dir,
        )
        .expect("common dir");
        ClaimKey {
            repo_key: claim::repo_key(&common),
            slug: slug.to_string(),
        }
    }

    /// A claim file of the retired `handoff` kind, as an older greenlift wrote
    /// one, with a fresh mtime.
    fn old_handoff(&self, repo: &str, slug: &str, id: &str, session: &str) {
        let key = self.claim_key(repo, slug);
        let dir = self.state.join("claims").join(&key.repo_key).join(slug);
        std::fs::create_dir_all(&dir).expect("claims dir");
        let now = claim::now_unix();
        let display = self.root.join(repo);
        let text = format!(
            "session = \"{session}\"\nkind = \"handoff\"\nclaimed_at = {now}\nrefreshed_at = {now}\nrepo = \"{}\"\n",
            display.display()
        );
        std::fs::write(dir.join(format!("{id}.toml")), text).expect("handoff file");
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn next_names_the_drive_with_every_ready_ticket_no_claim_holds_and_reserves_nothing() {
    let world = World::new("second");
    world.programme(
        "alpha",
        "p",
        &[
            ("t1", "afk", None),
            ("t2", "afk", None),
            ("t3", "afk", None),
            ("person", "hitl", None),
            ("later", "afk", Some("2999-01-01")),
        ],
    );
    let held = world.claim("alpha", "p", "t1", "session-held-by-someone");
    assert_eq!(held.status.code(), Some(0), "{}", text(&held.stderr));
    let before = claim_files(&world);

    let out = world.next("me", &["--from", "alpha:p"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "alpha p drive\tt2 t3\n");
    assert_eq!(text(&out.stderr), "");

    // Twice, by two sessions: the same line, no claim written.
    let again = world.next("you", &["--from", "alpha:p"]);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
    assert_eq!(text(&again.stdout), "alpha p drive\tt2 t3\n");
    assert_eq!(text(&again.stderr), "");
    assert_eq!(claim_files(&world), before, "nothing is reserved");
    assert_eq!(text(&again.stdout), text(&out.stdout));
    // An old caller's parse of the third field: `drive` is no ticket.
    let old = world.claim("alpha", "p", "drive", "me");
    assert_eq!(old.status.code(), Some(2), "{}", text(&old.stderr));
    assert!(
        text(&old.stderr).contains("drive is not a ticket id"),
        "{}",
        text(&old.stderr)
    );
    assert_eq!(claim_files(&world), before);
    // A busy lock does not stop `next`: it takes none.
    let lock = greenlift_core::procs::LockFile::try_acquire(
        &claim_files(&world)[0]
            .parent()
            .expect("slug dir")
            .join(".lock"),
    )
    .expect("opens")
    .expect("free");
    let busy = world.next("me", &["--from", "alpha:p"]);
    assert_eq!(busy.status.code(), Some(0), "{}", text(&busy.stderr));
    assert_eq!(text(&busy.stdout), text(&out.stdout));
    assert_eq!(claim_files(&world), before);
    drop(lock);

    let json = world.next("me", &["--from", "alpha:p", "--json"]);
    let shape: serde_json::Value = serde_json::from_slice(&json.stdout).expect("json");
    assert_eq!(
        shape,
        serde_json::json!({
            "repo": "alpha",
            "slug": "p",
            "drive": true,
            "ready": [{"id": "t2", "name": "t2"}, {"id": "t3", "name": "t3"}],
            "claimed": false,
        })
    );

    // The list is advisory: another session wins t2 after `next` named it.
    assert_eq!(
        world.claim("alpha", "p", "t2", "other").status.code(),
        Some(0)
    );
    assert_eq!(
        world.claim("alpha", "p", "t2", "driver").status.code(),
        Some(3)
    );
    // A driver that claimed the rest leaves nothing: exit 22 keeps its meaning.
    assert_eq!(
        world.claim("alpha", "p", "t3", "driver").status.code(),
        Some(0)
    );
    let parked = world.next("me", &["--from", "alpha:p"]);
    assert_eq!(parked.status.code(), Some(22));
    assert_eq!(text(&parked.stdout), "parked: next due 2999-01-01\n");
    let parked_json = world.next("me", &["--from", "alpha:p", "--json"]);
    assert_eq!(parked_json.status.code(), Some(22));
    let shape: serde_json::Value = serde_json::from_slice(&parked_json.stdout).expect("json");
    assert_eq!(
        shape,
        serde_json::json!({"parked": true, "next_due": "2999-01-01", "elsewhere": [], "elsewhere_partial": false})
    );
}

#[test]
fn without_from_next_names_the_drive_of_the_first_programme_with_nothing_held() {
    let world = World::new("anywhere");
    world.programme("alpha", "p", &[("t1", "afk", None), ("t2", "afk", None)]);
    world.programme("beta", "q", &[("u1", "afk", None)]);
    let held = world.claim("alpha", "p", "t1", "someone");
    assert_eq!(held.status.code(), Some(0), "{}", text(&held.stderr));
    let out = world.next("me", &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "beta q drive\tu1\n");
}

#[test]
fn an_exhausted_from_programme_parks_and_lists_the_others_in_order_without_claiming_there() {
    let world = World::new("elsewhere");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    world.programme("beta", "q", &[("q1", "afk", None)]);
    world.programme("beta", "r", &[("r1", "afk", None), ("r2", "afk", None)]);
    world.programme("alpha", "s", &[("s1", "afk", Some("2000-01-01"))]);
    let held = world.claim("alpha", "p", "t1", "someone-else");
    assert_eq!(held.status.code(), Some(0), "{}", text(&held.stderr));
    let before = claim_files(&world);

    let out = world.next("me", &["--from", "alpha:p"]);
    assert_eq!(out.status.code(), Some(22), "{}", text(&out.stderr));
    // Soonest due first, then most ready, then name; pasteable into --from.
    assert_eq!(
        text(&out.stdout),
        "parked: nothing due\n\
         ready elsewhere: alpha:s (1 ready)\n\
         ready elsewhere: beta:r (2 ready)\n\
         ready elsewhere: beta:q (1 ready)\n"
    );
    assert_eq!(text(&out.stderr), "");
    assert_eq!(claim_files(&world), before, "nothing is reserved elsewhere");

    let json = world.next("me", &["--from", "alpha:p", "--json"]);
    assert_eq!(json.status.code(), Some(22));
    let shape: serde_json::Value = serde_json::from_slice(&json.stdout).expect("json");
    assert_eq!(
        shape,
        serde_json::json!({
            "parked": true,
            "next_due": null,
            "elsewhere": [
                {"repo": "alpha", "slug": "s", "ready": 1},
                {"repo": "beta", "slug": "r", "ready": 2},
                {"repo": "beta", "slug": "q", "ready": 1},
            ],
            "elsewhere_partial": false,
        })
    );
    assert_eq!(claim_files(&world), before);
}

#[test]
fn next_skips_the_persons_tickets_and_names_the_soonest_future_due_date() {
    let world = World::new("park");
    world.programme(
        "alpha",
        "p",
        &[
            ("person", "hitl", None),
            ("later", "afk", Some("2999-01-01")),
            ("soon", "afk", Some("2998-06-01")),
        ],
    );
    let out = world.next("me", &["--from", "alpha:p"]);
    assert_eq!(out.status.code(), Some(22));
    assert_eq!(text(&out.stdout), "parked: next due 2998-06-01\n");
}

#[test]
fn a_refused_claim_exits_3_with_an_empty_stdout_and_the_ways_forward() {
    let world = World::new("refuse");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    assert_eq!(
        world
            .claim("alpha", "p", "t1", "holder-session-1")
            .status
            .code(),
        Some(0)
    );
    let out = world.claim("alpha", "p", "t1", "other-session");
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(text(&out.stdout), "");
    let stderr = text(&out.stderr);
    assert!(stderr.contains("holder-s"), "{stderr}");
    assert!(!stderr.contains("holder-session-1"), "{stderr}");
    assert!(
        stderr.contains("next: greenlift programme next --from alpha:p"),
        "{stderr}"
    );
    assert!(
        stderr.contains("greenlift programme claim p t1") && stderr.contains("--steal"),
        "{stderr}"
    );

    let dir = world.root.join("alpha");
    let stolen = world.run(&[
        "claim",
        "p",
        "t1",
        "--dir",
        dir.to_str().expect("utf8"),
        "--session",
        "other-session",
        "--steal",
    ]);
    assert_eq!(stolen.status.code(), Some(0), "{}", text(&stolen.stderr));

    let released = world.run(&[
        "release",
        "p",
        "t1",
        "--dir",
        dir.to_str().expect("utf8"),
        "--session",
        "other-session",
    ]);
    assert_eq!(released.status.code(), Some(0));
    assert_eq!(
        world.claim("alpha", "p", "t1", "third").status.code(),
        Some(0)
    );
}

#[test]
fn a_writing_command_without_a_session_exits_2_naming_both_ways_to_give_one() {
    let world = World::new("nosession");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    let dir = world.root.join("alpha");
    let out = world.run(&["claim", "p", "t1", "--dir", dir.to_str().expect("utf8")]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("--session") && stderr.contains("CLAUDE_CODE_SESSION_ID"),
        "{stderr}"
    );
}

#[test]
fn a_lock_that_stays_held_exits_1_naming_the_lock_and_the_retry() {
    let world = World::new("locked");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    let first = world.claim("alpha", "p", "t1", "s1");
    assert_eq!(first.status.code(), Some(0));
    let lock_path = std::fs::read_dir(world.state.join("claims"))
        .expect("claims dir")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .map(|path| path.join("p/.lock"))
        .find(|path| path.is_file())
        .expect("the slug lock file");
    let _held = greenlift_core::procs::LockFile::try_acquire(&lock_path)
        .expect("opens")
        .expect("free");
    let out = world.claim("alpha", "p", "t1", "s2");
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains(lock_path.to_str().expect("utf8")),
        "{stderr}"
    );
    // The programme driver retries a claim's exit 1 only on this wording
    // (the programme skill's Drive section); a rewording turns every lock
    // wait into a stop.
    assert!(stderr.contains("stayed held for"), "{stderr}");
    assert!(!stderr.contains("waiting for the claim lock"), "{stderr}");
    assert!(
        stderr.contains("next: greenlift programme claim p t1"),
        "{stderr}"
    );
}

/// A claim that waits behind another writer whose claims do get written is
/// served, however long past the stall, and says once what it waits for.
#[test]
fn a_claim_behind_a_busy_lock_is_served_and_says_once_that_it_waits() {
    use std::io::{BufRead, BufReader};
    const WAITING: &str = "waiting for the claim lock";
    let world = World::new("busy-lock");
    world.programme("alpha", "p", &[("t1", "afk", None), ("t2", "afk", None)]);
    let store = Store::in_state_dir(&world.state);
    let now = claim::now_unix();
    let lock = store
        .lock(&world.claim_key("alpha", "p"), claim::LOCK_WAIT, now)
        .expect("lock");
    let dir = world.root.join("alpha");
    let mut claimant = world
        .command(&["claim", "p", "t1", "--session", "waits", "--dir"])
        .arg(&dir)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawns");
    let stderr = claimant.stderr.take().expect("piped");
    let (said, lines) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let _ = said.send(line.expect("utf8")); // the test may have failed
        }
    });
    // The holder writes until the claimant says it waits, however long the
    // claimant takes to start; a claimant that gives up ends the lines.
    let mut heard = Vec::new();
    while !heard.iter().any(|line: &String| line.contains(WAITING)) {
        lock.claim_work("t2", "holder", "/r", claim::Contest::Refuse, now)
            .expect("claim_work");
        match lines.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(line) => heard.push(line),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                panic!("the claimant ended without waiting: {heard:?}")
            }
        }
    }
    drop(lock);
    let status = claimant.wait().expect("claimant");
    reader.join().expect("reader");
    heard.extend(lines.iter());
    assert_eq!(status.code(), Some(0), "{heard:?}");
    let waits = heard.iter().filter(|line| line.contains(WAITING)).count();
    assert_eq!(waits, 1, "{heard:?}");
}

#[test]
fn two_concurrent_claims_over_an_old_handoff_file_give_one_winner() {
    let world = Arc::new(World::new("old-handoff"));
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    world.old_handoff("alpha", "p", "t1", "old");
    let key = world.claim_key("alpha", "p");
    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = ["racer-a", "racer-b"]
        .into_iter()
        .map(|session| {
            let (world, key, barrier) = (Arc::clone(&world), key.clone(), Arc::clone(&barrier));
            std::thread::spawn(move || {
                barrier.wait();
                let store = Store::in_state_dir(&world.state);
                let now = claim::now_unix();
                let lock = store.lock(&key, claim::LOCK_WAIT, now).expect("lock");
                lock.claim_work("t1", session, "/r", claim::Contest::Refuse, now)
                    .expect("claim_work")
            })
        })
        .collect();
    let taken: Vec<claim::Taken> = handles
        .into_iter()
        .map(|handle| handle.join().expect("thread"))
        .collect();
    let created = taken
        .iter()
        .filter(|t| {
            matches!(
                t,
                claim::Taken::Claimed {
                    how: claim::Acquired::Created,
                    ..
                }
            )
        })
        .count();
    let refused = taken
        .iter()
        .filter(|t| matches!(t, claim::Taken::Refused { .. }))
        .count();
    assert_eq!((created, refused), (1, 1), "{taken:?}");
}

fn programme_dir(world: &World, repo: &str, slug: &str) -> String {
    world
        .root
        .join(repo)
        .join("docs/programmes")
        .join(slug)
        .to_str()
        .expect("utf8")
        .to_string()
}

fn claimed_world(tag: &str) -> World {
    let world = World::new(tag);
    world.programme("alpha", "p", &[("t1", "afk", None), ("t2", "afk", None)]);
    let claimed = world.claim("alpha", "p", "t1", "abcdef0123456789");
    assert_eq!(claimed.status.code(), Some(0), "{}", text(&claimed.stderr));
    world
}

#[test]
fn frontier_leaves_a_claimed_ticket_out_and_all_shows_it_as_the_fifth_field() {
    let world = claimed_world("frontier-text");
    let dir = programme_dir(&world, "alpha", "p");

    let ready = world.run(&["frontier", &dir, "--no-fetch"]);
    assert_eq!(ready.status.code(), Some(0), "{}", text(&ready.stderr));
    let ready = text(&ready.stdout);
    assert!(ready.contains("t2\t") && !ready.contains("t1\t"), "{ready}");

    let all = world.run(&["frontier", &dir, "--no-fetch", "--all"]);
    let all = text(&all.stdout);
    let rows: Vec<Vec<&str>> = all.lines().map(|line| line.split('\t').collect()).collect();
    assert_eq!(rows.len(), 2, "{all}");
    assert!(rows.iter().all(|row| row.len() == 5), "five fields: {all}");
    let t1 = rows.iter().find(|row| row[0] == "t1").expect("t1");
    assert_eq!(t1[4], "claimed abcdef01 0m", "{all}");
    let t2 = rows.iter().find(|row| row[0] == "t2").expect("t2");
    assert_eq!(t2[4], "", "{all}");
}

#[test]
fn frontier_and_show_json_keep_in_flight_and_add_held_by() {
    let world = claimed_world("frontier-json");
    let dir = programme_dir(&world, "alpha", "p");

    let all = world.run(&["frontier", &dir, "--no-fetch", "--all", "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&all.stdout).expect("json");
    let by_id = |id: &str| {
        rows.as_array()
            .expect("array")
            .iter()
            .find(|row| row["id"] == id)
            .expect("row")
            .clone()
    };
    assert_eq!(by_id("t1")["held_by"]["holder"], "claim");
    assert_eq!(by_id("t1")["held_by"]["session"], "abcdef0123456789");
    assert_eq!(by_id("t1")["held_by"]["kind"], "work");
    assert!(by_id("t1")["branch"].is_null());
    assert!(by_id("t2")["held_by"].is_null());

    let show = world.run(&["show", &dir, "--no-fetch", "--json"]);
    let shown: serde_json::Value = serde_json::from_slice(&show.stdout).expect("json");
    assert_eq!(shown["counts"]["in_flight"], 1);
    assert_eq!(shown["in_flight"][0]["id"], "t1");
    assert_eq!(
        shown["in_flight"][0]["held_by"]["session"],
        "abcdef0123456789"
    );

    let text_out = text(&world.run(&["show", &dir, "--no-fetch"]).stdout);
    assert!(
        text_out.contains("In flight\n  t1 (t1): claimed abcdef01 0m\n"),
        "{text_out}"
    );
}

#[test]
fn a_released_claim_lets_the_ticket_back_onto_the_frontier() {
    let world = claimed_world("release");
    let dir = world.root.join("alpha");
    let released = world.run(&[
        "release",
        "p",
        "t1",
        "--dir",
        dir.to_str().expect("utf8"),
        "--session",
        "abcdef0123456789",
    ]);
    assert_eq!(
        released.status.code(),
        Some(0),
        "{}",
        text(&released.stderr)
    );
    let ready = world.run(&[
        "frontier",
        &programme_dir(&world, "alpha", "p"),
        "--no-fetch",
    ]);
    assert!(
        text(&ready.stdout).contains("t1\t"),
        "{}",
        text(&ready.stdout)
    );
}

#[test]
fn a_claim_prints_the_ticket_as_repo_slug_id_on_stderr() {
    let world = World::new("wording");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    let first = world.claim("alpha", "p", "t1", "s1");
    assert!(
        text(&first.stderr).contains("greenlift: claimed alpha p t1\n"),
        "{}",
        text(&first.stderr)
    );
    let again = world.claim("alpha", "p", "t1", "s1");
    assert!(
        text(&again.stderr).contains("greenlift: refreshed your claim on alpha p t1\n"),
        "{}",
        text(&again.stderr)
    );
    let refused = world.claim("alpha", "p", "t1", "s2");
    let stderr = text(&refused.stderr);
    assert!(
        stderr.contains("greenlift: alpha p t1 is held by s1 ("),
        "{stderr}"
    );
    assert!(
        stderr.contains(
            "to take it over (only when the person says so):\ngreenlift programme claim p t1"
        ),
        "{stderr}"
    );
}

#[test]
fn a_from_programme_that_fails_to_load_exits_1_and_only_a_failed_load_without_from_refuses_to_park()
{
    let world = World::new("broken");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    std::fs::write(
        world.root.join("alpha/docs/programmes/p/t9.md"),
        [0xff, 0xfe, 0xfd],
    )
    .expect("a ticket that does not read");
    let from_broken = world.next("me", &["--from", "alpha:p"]);
    assert_eq!(
        from_broken.status.code(),
        Some(1),
        "{}",
        text(&from_broken.stderr)
    );
    assert_eq!(text(&from_broken.stdout), "");

    // Another programme failing to load cannot hide a ticket of beta:q, so
    // the park stands, flagged partial.
    world.programme("beta", "q", &[("person", "hitl", None)]);
    let parks = world.next("me", &["--from", "beta:q"]);
    assert_eq!(parks.status.code(), Some(22), "{}", text(&parks.stderr));
    assert_eq!(text(&parks.stdout), "parked: nothing due\n");
    assert!(
        text(&parks.stderr).contains(
            "greenlift: the ready-elsewhere list may be partial: a programme failed to load (see above)"
        ),
        "{}",
        text(&parks.stderr)
    );
    let json = world.next("me", &["--from", "beta:q", "--json"]);
    assert_eq!(json.status.code(), Some(22));
    let shape: serde_json::Value = serde_json::from_slice(&json.stdout).expect("json");
    assert_eq!(shape["elsewhere_partial"], serde_json::json!(true));

    let would_park = world.next("me", &[]);
    assert_eq!(
        would_park.status.code(),
        Some(1),
        "{}",
        text(&would_park.stderr)
    );
    assert_eq!(text(&would_park.stdout), "");
}

// --- claim files ---

/// Every claim file under the state directory.
fn claim_files(world: &World) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for repo in std::fs::read_dir(world.state.join("claims")).expect("claims dir") {
        let repo = repo.expect("entry").path();
        if !repo.is_dir() || repo.file_name().is_some_and(|name| name == "ended") {
            continue;
        }
        for slug in std::fs::read_dir(&repo).expect("repo dir") {
            let slug = slug.expect("entry").path();
            if !slug.is_dir() {
                continue;
            }
            for file in std::fs::read_dir(&slug).expect("slug dir") {
                let file = file.expect("entry").path();
                if file.extension().is_some_and(|ext| ext == "toml") {
                    files.push(file);
                }
            }
        }
    }
    files.sort();
    files
}

impl World {}

/// A `greenbelay` first on `PATH` that logs its arguments and prints a
/// prepared board answer, so the claim's question to the board is exercised
/// through the real binary without a real board.
struct FakeBoard {
    bin: PathBuf,
    answer: PathBuf,
    log: PathBuf,
}

const FAKE_BOARD_SCRIPT: &str =
    "#!/bin/sh\necho \"$@\" >> \"$FAKE_LOG\"\ncat \"$FAKE_ANSWER\"\nexit \"${FAKE_EXIT:-0}\"\n";

impl World {
    fn fake_board(&self, answer: &str) -> FakeBoard {
        use std::os::unix::fs::PermissionsExt;
        let bin = self.root.join("fakebin");
        std::fs::create_dir_all(&bin).expect("fake bin");
        let script = bin.join("greenbelay");
        std::fs::write(&script, FAKE_BOARD_SCRIPT).expect("fake greenbelay");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let fake = FakeBoard {
            bin,
            answer: self.root.join("board-answer.json"),
            log: self.root.join("board-calls.log"),
        };
        fake.answers(answer);
        fake
    }

    fn claim_command(
        &self,
        fake: Option<&FakeBoard>,
        slug: &str,
        id: &str,
        session: &str,
    ) -> Command {
        let dir = self.root.join("alpha");
        let mut command = self.command(&[
            "claim",
            slug,
            id,
            "--dir",
            dir.to_str().expect("utf8"),
            "--session",
            session,
        ]);
        match fake {
            Some(fake) => fake.on_path(&mut command),
            None => {
                command.env("PATH", "/usr/bin:/bin");
            }
        }
        command
    }
}

impl FakeBoard {
    fn answers(&self, json: &str) {
        std::fs::write(&self.answer, json).expect("answer");
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn on_path(&self, command: &mut Command) {
        let path = std::env::var("PATH").unwrap_or_default();
        command
            .env("PATH", format!("{}:{path}", self.bin.display()))
            .env("FAKE_ANSWER", &self.answer)
            .env("FAKE_LOG", &self.log);
    }
}

/// One board repository with one in-flight worktree that names `key`.
fn board_with(path: &str, branch: &str, key: &str, plan_id: Option<&str>) -> String {
    let plan_id = plan_id.map_or("null".to_string(), |id| format!("\"{id}\""));
    format!(
        "[{{\"repo\":\"alpha\",\"path\":\"/x/alpha\",\"worktrees\":[{{\"path\":\"{path}\",\"branch\":\"{branch}\",\"merged\":false,\"plans\":[\"Session-start size notice\"],\"tickets\":[{{\"key\":\"{key}\",\"plan_id\":{plan_id}}}],\"tip_age_secs\":3600,\"programme_ticket\":null,\"sessions\":[{{\"id\":\"s\",\"last_seen_secs\":5}}]}}],\"landed\":[]}}]"
    )
}

fn one_ticket_world(tag: &str) -> World {
    let world = World::new(tag);
    world.programme(
        "alpha",
        "p",
        &[
            ("t1", "afk", None),
            ("t2", "afk", None),
            ("t3", "afk", None),
        ],
    );
    world
}

#[test]
fn a_plan_on_another_branch_holds_the_ticket_and_claim_exits_3_with_the_holder_line() {
    let world = one_ticket_world("plan-held");
    let fake = world.fake_board(&board_with(
        "/w/greenbelay-wt-size-notice",
        "feat/session-start-size-notice",
        "alpha:p/t1",
        Some("p-1"),
    ));
    let out = world
        .claim_command(Some(&fake), "p", "t1", "me")
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    let stderr = text(&out.stderr);
    let mut lines = stderr.lines();
    assert_eq!(
        lines.next(),
        Some("greenlift: alpha p t1 is held by alpha:feat/session-start-size-notice"),
        "{stderr}"
    );
    assert_eq!(lines.next(), Some("  plan: Session-start size notice"));
    assert_eq!(
        lines.next(),
        Some("  worktree: /w/greenbelay-wt-size-notice (session live), last commit 1h ago")
    );
    assert!(stderr.contains("next: greenlift programme next --from alpha:p"));
    assert!(stderr.contains("greenlift programme claim p t1") && stderr.contains("--steal"));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0], "board --repo alpha --ticket alpha:p/t1 --json");
}

#[test]
fn an_empty_board_lets_the_claim_through_and_steal_never_asks() {
    let world = one_ticket_world("plan-free");
    let fake = world.fake_board("[]");
    let out = world
        .claim_command(Some(&fake), "p", "t1", "me")
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));

    let held = board_with("/w/other", "feat/x", "alpha:p/t2", None);
    fake.answers(&held);
    let mut steal = world.claim_command(Some(&fake), "p", "t2", "me");
    steal.arg("--steal");
    let out = steal.output().expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(fake.calls().len(), 1, "--steal skips the question");
}

#[test]
fn the_sessions_own_worktree_and_its_own_claim_are_never_a_holder() {
    let world = one_ticket_world("plan-own");
    let own = world.root.join("own-worktree");
    let inside = own.join("crates");
    std::fs::create_dir_all(&inside).expect("cwd");
    let fake = world.fake_board(&board_with(
        own.to_str().expect("utf8"),
        "feat/mine",
        "alpha:p/t1",
        None,
    ));
    let mut command = world.claim_command(Some(&fake), "p", "t1", "me");
    command.current_dir(&inside);
    let out = command.output().expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("has no plan-id"),
        "the missing plan-id is logged: {}",
        text(&out.stderr)
    );

    fake.answers(&board_with("/w/other", "feat/x", "alpha:p/t1", Some("p-9")));
    let before = fake.calls().len();
    let again = world
        .claim_command(Some(&fake), "p", "t1", "me")
        .output()
        .expect("greenlift runs");
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
    assert_eq!(
        fake.calls().len(),
        before,
        "a held claim never asks the board"
    );
}

#[test]
fn a_pointer_with_the_same_plan_id_is_exempt_and_another_plan_id_holds() {
    let world = one_ticket_world("plan-id");
    let here = world.root.join("pointer-worktree");
    std::fs::create_dir_all(&here).expect("cwd");
    let two = |canonical_id: &str| {
        format!(
            "[{{\"repo\":\"alpha\",\"worktrees\":[{{\"path\":\"{here}\",\"branch\":\"feat/pointer\",\"plans\":[\"A\"],\"tickets\":[{{\"key\":\"alpha:p/t1\",\"plan_id\":\"p-1\"}}]}},{{\"path\":\"/w/canonical\",\"branch\":\"feat/canonical\",\"plans\":[\"A\"],\"tickets\":[{{\"key\":\"alpha:p/t1\",\"plan_id\":\"{canonical_id}\"}}]}}]}}]",
            here = here.display()
        )
    };
    let fake = world.fake_board(&two("p-1"));
    let mut command = world.claim_command(Some(&fake), "p", "t1", "me");
    command.current_dir(&here);
    let out = command.output().expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));

    let other = one_ticket_world("plan-id-other");
    let fake = other.fake_board(&two("p-2"));
    let mut command = other.claim_command(Some(&fake), "p", "t1", "me");
    command.current_dir(&here);
    let out = command.output().expect("greenlift runs");
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("held by alpha:feat/canonical"));
}

#[test]
fn a_board_that_cannot_answer_prints_one_line_and_the_claim_goes_on() {
    let world = one_ticket_world("plan-cannot");
    let expected = "greenlift: could not ask greenbelay board who holds t3: ";

    let out = world
        .claim_command(None, "p", "t3", "absent")
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr).matches(expected).count(), 1);
    assert!(text(&out.stderr).contains("not installed"));

    for (index, exit) in ["1", "2"].into_iter().enumerate() {
        let fake = world.fake_board("[]");
        let ticket = format!("t{}", index + 1);
        let mut command = world.claim_command(Some(&fake), "p", &ticket, "failing");
        command.env("FAKE_EXIT", exit);
        let out = command.output().expect("greenlift runs");
        assert_eq!(
            out.status.code(),
            Some(0),
            "exit {exit}: {}",
            text(&out.stderr)
        );
        assert_eq!(
            text(&out.stderr)
                .matches("could not ask greenbelay board")
                .count(),
            1,
            "exit {exit}: {}",
            text(&out.stderr)
        );
        assert!(text(&out.stderr).contains(&format!("greenbelay exited {exit}")));
    }
}

#[test]
fn entries_without_a_tickets_field_are_not_an_answer() {
    let world = one_ticket_world("plan-old");
    let fake = world.fake_board(
        "[{\"repo\":\"alpha\",\"worktrees\":[{\"path\":\"/w\",\"branch\":\"feat/x\",\"plans\":[\"A\"]}]}]",
    );
    let out = world
        .claim_command(Some(&fake), "p", "t1", "me")
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("could not ask greenbelay board who holds t1")
            && text(&out.stderr).contains("no `tickets` field"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_bad_board_timeout_warns_and_a_slow_board_is_stopped_at_the_deadline_with_no_orphan() {
    let world = one_ticket_world("plan-slow");
    let fake = world.fake_board("[]");
    let mut warned = world.claim_command(Some(&fake), "p", "t2", "me");
    warned.env("GREENLIFT_BOARD_TIMEOUT", "soon");
    let out = warned.output().expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("GREENLIFT_BOARD_TIMEOUT=soon"));

    let pids = world.root.join("pids");
    let script = fake.bin.join("greenbelay");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho $$ >> '{pids}'\nsleep 30 &\necho $! >> '{pids}'\nsleep 30\n",
            pids = pids.display()
        ),
    )
    .expect("slow fake");
    let mut command = world.claim_command(Some(&fake), "p", "t1", "me");
    command.env("GREENLIFT_BOARD_TIMEOUT", "1");
    let started = std::time::Instant::now();
    let out = command.output().expect("greenlift runs");
    let elapsed = started.elapsed();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(elapsed < std::time::Duration::from_secs(10), "{elapsed:?}");
    assert_eq!(
        text(&out.stderr)
            .matches("could not ask greenbelay board who holds t1")
            .count(),
        1,
        "{}",
        text(&out.stderr)
    );
    let recorded = std::fs::read_to_string(&pids).expect("the fake ran");
    let recorded: Vec<i32> = recorded
        .lines()
        .filter_map(|line| line.parse().ok())
        .collect();
    assert_eq!(recorded.len(), 2, "{recorded:?}");
    let gone = |pid: i32| {
        // SAFETY: signal 0 only probes whether the process exists.
        unsafe { libc::kill(pid, 0) != 0 }
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while recorded.iter().any(|pid| !gone(*pid)) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        recorded.iter().all(|pid| gone(*pid)),
        "orphans: {recorded:?}"
    );
}

// --- ADR-0095: a map's status gates claiming ---

impl World {
    /// Gives `slug`'s map the front matter `block` (the whole block, fences included).
    fn set_front_matter(&self, repo: &str, slug: &str, block: &str) {
        let path = self
            .root
            .join(repo)
            .join("docs/programmes")
            .join(slug)
            .join("map.md");
        std::fs::write(path, format!("{block}{MAP}")).expect("map");
    }
}

const APPROVED: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\n+++\n";

#[test]
fn a_claim_on_a_proposed_abandoned_or_invalid_map_exits_8_and_writes_nothing() {
    let cases = [
        (
            "+++\nstatus = \"proposed\"\n+++\n",
            "p is proposed: approve it first (programme skill, Chart step 5)\n",
        ),
        (
            "+++\nstatus = \"abandoned\"\n+++\n",
            "p is abandoned: file new work in the follow-ups map\n",
        ),
        (
            "+++\nstatus = \"nope\"\n+++\n",
            "p has invalid map status: run greenlift programme check ",
        ),
    ];
    for (index, (block, stderr)) in cases.into_iter().enumerate() {
        let world = World::new(&format!("map-refused-{index}"));
        world.programme("alpha", "p", &[("t1", "afk", None)]);
        world.set_front_matter("alpha", "p", block);
        let out = world.claim("alpha", "p", "t1", "aaaaaaaa-session");
        assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "");
        assert!(
            text(&out.stderr).starts_with(stderr) && text(&out.stderr).ends_with('\n'),
            "{}",
            text(&out.stderr)
        );
        assert!(
            !world.state.join("claims").exists() || claim_files(&world).is_empty(),
            "a refused claim writes no claim file"
        );
    }
}

#[test]
fn a_claim_succeeds_on_done_legacy_approved_and_standing_maps() {
    let blocks = [
        "+++\nstatus = \"done\"\napproved = \"2026-12-03\"\n+++\n",
        "",
        APPROVED,
        "+++\nstatus = \"standing\"\n+++\n",
    ];
    for (index, block) in blocks.into_iter().enumerate() {
        let world = World::new(&format!("map-claimable-{index}"));
        world.programme("alpha", "p", &[("t1", "afk", None)]);
        world.set_front_matter("alpha", "p", block);
        let out = world.pass_claim("alpha", "p", "t1", "aaaaaaaa-session");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "");
    }
}

#[test]
fn a_hand_claim_on_a_map_the_tick_drives_is_refused_and_writes_nothing() {
    for (index, block) in [APPROVED, "+++\nstatus = \"standing\"\n+++\n"]
        .into_iter()
        .enumerate()
    {
        let world = World::new(&format!("tick-driven-{index}"));
        world.programme("alpha", "p", &[("t1", "afk", None)]);
        world.set_front_matter("alpha", "p", block);
        let out = world.claim("alpha", "p", "t1", "aaaaaaaa-session");
        assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "");
        let err = text(&out.stderr);
        assert!(err.contains("p is driven by the tick"), "{err}");
        assert!(err.contains("nothing claimed"), "{err}");
        assert!(err.contains("pause"), "{err}");
        assert!(err.lines().skip(1).all(|line| line.len() < 80), "{err}");
        assert_eq!(err.lines().count(), 3, "{err}");
        assert!(
            !world.state.join("claims").exists() || claim_files(&world).is_empty(),
            "a refused claim writes no claim file"
        );
    }
    // A legacy map has no tick: a hand drive stays as it was.
    let world = World::new("tick-driven-legacy");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    world.set_front_matter("alpha", "p", "");
    let out = world.claim("alpha", "p", "t1", "aaaaaaaa-session");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
}

#[test]
fn a_ticket_session_refreshes_its_own_claim_on_a_map_the_tick_drives() {
    let world = World::new("tick-driven-refresh");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    world.set_front_matter("alpha", "p", APPROVED);
    let out = world.pass_claim("alpha", "p", "t1", "aaaaaaaa-session");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let out = world.claim("alpha", "p", "t1", "aaaaaaaa-session");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let out = world.claim("alpha", "p", "t1", "bbbbbbbb-session");
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("is driven by the tick"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_refusal_of_a_map_read_from_origin_says_which_ref_and_to_fetch() {
    let world = World::new("refused-from-ref");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    world.set_front_matter("alpha", "p", "+++\nstatus = \"proposed\"\n+++\n");
    let alpha = world.root.join("alpha");
    git(&alpha, &["add", "docs"]);
    git(&alpha, &["commit", "-q", "-m", "chart p"]);
    git(&alpha, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let out = world.claim("alpha", "p", "t1", "aaaaaaaa-session");
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stderr),
        "p is proposed: approve it first (programme skill, Chart step 5) (read from origin/main; git fetch origin if the approval just merged)\n"
    );
    let working = World::new("refused-from-tree");
    working.programme("alpha", "p", &[("t1", "afk", None)]);
    working.set_front_matter("alpha", "p", "+++\nstatus = \"proposed\"\n+++\n");
    let out = working.claim("alpha", "p", "t1", "aaaaaaaa-session");
    assert!(
        !text(&out.stderr).contains("read from"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn next_leaves_out_a_proposed_map_and_parks_when_it_is_the_only_one() {
    let world = World::new("next-proposed");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    world.programme("alpha", "q", &[("t2", "afk", None)]);
    world.set_front_matter("alpha", "p", "+++\nstatus = \"proposed\"\n+++\n");
    let out = world.next("aaaaaaaa-session", &[]);
    assert_eq!(
        text(&out.stdout),
        "alpha q drive\tt2\n",
        "{}",
        text(&out.stderr)
    );
    world.set_front_matter("alpha", "q", "+++\nstatus = \"abandoned\"\n+++\n");
    let out = world.next("aaaaaaaa-session", &[]);
    assert_eq!(out.status.code(), Some(22));
    let out = world.next("aaaaaaaa-session", &["--from", "alpha:p"]);
    assert_eq!(out.status.code(), Some(22));
    assert_eq!(text(&out.stdout), "");
    assert!(
        text(&out.stderr).contains("p is proposed"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn programme_adopt_is_gone_and_exits_2_as_an_unrecognized_subcommand() {
    let world = World::new("adopt-gone");
    let out = world.run(&["adopt", "--previous", "x"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    assert!(
        text(&out.stderr).contains("unrecognized subcommand"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn next_help_names_no_claim_flag_and_the_flag_is_refused() {
    let world = World::new("next-help");
    let refused = world.run(&["next", "--claim"]);
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused.stderr));
    let out = world.run(&["next", "--help"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        !text(&out.stdout).contains("--claim"),
        "{}",
        text(&out.stdout)
    );
    let listing = world.run(&["--help"]);
    assert_eq!(listing.status.code(), Some(0), "{}", text(&listing.stderr));
    assert!(
        !text(&listing.stdout).contains("adopt"),
        "{}",
        text(&listing.stdout)
    );
}

// --- fleet-orchestrator t13: a map's `pause` key ---

const PAUSED_UNTIL_2999: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\npause = { reason = \"laptop saturated\", until = \"2999-01-01\" }\n+++\n";
const PAUSE_LIFTED_2000: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\npause = { reason = \"laptop saturated\", until = \"2000-01-01\" }\n+++\n";

#[test]
fn a_held_pause_is_listed_by_no_reader_and_a_lifted_one_changes_nothing() {
    let world = World::new("pause-readers");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    world.programme("alpha", "q", &[("t2", "afk", None)]);
    world.set_front_matter("alpha", "p", PAUSED_UNTIL_2999);
    let dir = programme_dir(&world, "alpha", "p");

    // frontier: nothing ready, and it says why.
    let out = world.run(&["frontier", &dir, "--no-fetch"]);
    assert_eq!(text(&out.stdout), "", "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("p is paused: laptop saturated (until 2999-01-01)"),
        "{}",
        text(&out.stderr)
    );

    // list: the reason and `until` show.
    let root = world.root.to_str().expect("utf8");
    let out = world.run(&["list", "--root", root, "--no-fetch"]);
    assert!(
        text(&out.stdout).contains("paused: laptop saturated (until 2999-01-01)"),
        "{}",
        text(&out.stdout)
    );
    let out = world.run(&["list", "--root", root, "--no-fetch", "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    let paused: Vec<_> = rows
        .as_array()
        .expect("rows")
        .iter()
        .filter(|row| !row["paused"].is_null())
        .collect();
    assert_eq!(paused.len(), 1);
    assert_eq!(paused[0]["paused"]["until"], "2999-01-01");

    // next: the paused programme is never picked; asked by name it parks.
    let out = world.next("aaaaaaaa-session", &[]);
    assert_eq!(text(&out.stdout), "alpha q drive\tt2\n");
    let out = world.next("aaaaaaaa-session", &["--from", "alpha:p"]);
    assert_eq!(out.status.code(), Some(22), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "parked: paused\n");
    assert!(
        text(&out.stderr).contains("p is paused"),
        "{}",
        text(&out.stderr)
    );

    // claim: refused with exit 8, nothing written.
    let out = world.claim("alpha", "p", "t1", "aaaaaaaa-session");
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    assert!(
        text(&out.stderr).starts_with("p is paused: laptop saturated (until 2999-01-01)"),
        "{}",
        text(&out.stderr)
    );
    assert!(
        !world.state.join("claims").exists() || claim_files(&world).is_empty(),
        "a refused claim writes no claim file"
    );

    // Once the date passes the programme is whole again.
    world.set_front_matter("alpha", "p", PAUSE_LIFTED_2000);
    let out = world.run(&["frontier", &dir, "--no-fetch"]);
    assert!(
        text(&out.stdout).starts_with("t1\t"),
        "{}",
        text(&out.stdout)
    );
    let out = world.pass_claim("alpha", "p", "t1", "aaaaaaaa-session");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
}

#[test]
fn check_reports_a_malformed_pause_key_and_a_good_one_passes() {
    let world = World::new("pause-check");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    let dir = programme_dir(&world, "alpha", "p");
    world.set_front_matter("alpha", "p", PAUSED_UNTIL_2999);
    let out = world.run(&["check", &dir]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    for (index, bad) in [
        "pause = \"later\"",
        "pause = { reason = \"x\" }",
        "pause = { until = \"2999-01-01\" }",
        "pause = { reason = \"x\", until = \"someday\" }",
        "pause = { reason = \"x\", until = \"a:b\" }",
        "pause = { reason = \"x\", until = \"2999-01-01\", extra = 1 }",
    ]
    .into_iter()
    .enumerate()
    {
        world.set_front_matter(
            "alpha",
            "p",
            &format!("+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\n{bad}\n+++\n"),
        );
        let out = world.run(&["check", &dir]);
        assert_ne!(out.status.code(), Some(0), "case {index}: {bad}");
        let all = format!("{}{}", text(&out.stdout), text(&out.stderr));
        assert!(all.contains("pause"), "case {index}: {all}");
    }
}

#[test]
fn a_pause_until_a_ticket_holds_while_it_is_open_and_when_its_repository_is_unreadable() {
    let world = World::new("pause-ticket");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    world.programme("beta", "gate", &[("g1", "afk", None)]);
    let beta = world.root.join("beta");
    git(&beta, &["add", "docs"]);
    git(&beta, &["commit", "-q", "-m", "chart gate"]);
    git(&beta, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let held = |until: &str| {
        format!("+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\npause = {{ reason = \"wait\", until = \"{until}\" }}\n+++\n")
    };
    let dir = programme_dir(&world, "alpha", "p");
    world.set_front_matter("alpha", "p", &held("beta:gate/g1"));
    let out = world.claim("alpha", "p", "t1", "aaaaaaaa-session");
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));

    // An unreadable repository keeps the pause and names the cause.
    world.set_front_matter("alpha", "p", &held("nowhere:gate/g1"));
    let out = world.run(&["frontier", &dir, "--no-fetch"]);
    assert_eq!(text(&out.stdout), "");
    assert!(
        text(&out.stderr).contains("cannot be read"),
        "{}",
        text(&out.stderr)
    );

    // Closing the ticket on origin lifts it.
    let closed = ticket("afk", None, "g1").replace("status = \"open\"", "status = \"closed\"");
    std::fs::write(beta.join("docs/programmes/gate/g1.md"), closed).expect("close");
    git(&beta, &["add", "docs"]);
    git(&beta, &["commit", "-q", "-m", "close g1"]);
    git(&beta, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    world.set_front_matter("alpha", "p", &held("beta:gate/g1"));
    let out = world.pass_claim("alpha", "p", "t1", "aaaaaaaa-session");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
}

// --- fleet-orchestrator t29: a holder's refresh passes a paused map ---

/// The `refreshed_at` of the world's one claim file (claims are TOML).
fn refreshed_at_of(world: &World) -> i64 {
    let files = claim_files(world);
    assert_eq!(files.len(), 1, "{files:?}");
    let text = std::fs::read_to_string(&files[0]).expect("read claim");
    text.lines()
        .find_map(|line| line.strip_prefix("refreshed_at = "))
        .expect("refreshed_at line")
        .trim()
        .parse()
        .expect("refreshed_at number")
}

/// Moves every claim file's `refreshed_at` back by `secs`.
fn backdate_claims(world: &World, secs: i64) {
    for file in claim_files(world) {
        let text = std::fs::read_to_string(&file).expect("read claim");
        let mut moved = String::new();
        for line in text.lines() {
            match line.strip_prefix("refreshed_at = ") {
                Some(at) => {
                    let at: i64 = at.trim().parse().expect("refreshed_at number");
                    moved.push_str(&format!("refreshed_at = {}\n", at - secs));
                }
                None => {
                    moved.push_str(line);
                    moved.push('\n');
                }
            }
        }
        std::fs::write(&file, moved).expect("write claim");
    }
}

/// The bytes of every claim file, in path order.
fn claim_bytes(world: &World) -> Vec<Vec<u8>> {
    claim_files(world)
        .iter()
        .map(|file| std::fs::read(file).expect("read claim"))
        .collect()
}

const PAUSED_ALPHA_UNTIL_2999: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\npause = { reason = \"laptop saturated\", until = \"2999-01-01\" }\n+++\n";

#[test]
fn a_holders_refresh_passes_a_paused_map_and_every_other_claim_is_refused() {
    let world = World::new("pause-holder");
    world.programme("alpha", "p", &[("t1", "afk", None), ("t2", "afk", None)]);
    let dir = world.root.join("alpha");
    let dir = dir.to_str().expect("utf8").to_string();
    assert_eq!(world.claim("alpha", "p", "t1", "s1").status.code(), Some(0));
    backdate_claims(&world, 100);
    let backdated = refreshed_at_of(&world);
    let before = claim_bytes(&world);
    world.set_front_matter("alpha", "p", PAUSED_ALPHA_UNTIL_2999);

    // The holder refreshes: exit 0, the existing refresh line, nothing on
    // stdout, no pause line, and the claim's refresh time moves.
    let out = world.claim("alpha", "p", "t1", "s1");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("greenlift: refreshed your claim on alpha p t1\n"),
        "{stderr}"
    );
    assert!(!stderr.contains("is paused"), "{stderr}");
    let refreshed = refreshed_at_of(&world);
    assert!(refreshed > backdated, "{refreshed} <= {backdated}");

    // Another session on the same ticket: exit 8, and the holder's claim
    // stays byte-for-byte, with and without --steal.
    let before_refused = claim_bytes(&world);
    let refused = world.claim("alpha", "p", "t1", "s2");
    assert_eq!(refused.status.code(), Some(8), "{}", text(&refused.stderr));
    assert!(
        text(&refused.stderr).starts_with("p is paused:"),
        "{}",
        text(&refused.stderr)
    );
    let steal = world.run(&[
        "claim",
        "p",
        "t1",
        "--dir",
        &dir,
        "--session",
        "s2",
        "--steal",
    ]);
    assert_eq!(steal.status.code(), Some(8), "{}", text(&steal.stderr));
    assert!(
        text(&steal.stderr).starts_with("p is paused:"),
        "{}",
        text(&steal.stderr)
    );
    assert_eq!(claim_bytes(&world), before_refused);

    // The holder's claim of another ticket is a new claim: refused, nothing written.
    let other = world.claim("alpha", "p", "t2", "s1");
    assert_eq!(other.status.code(), Some(8), "{}", text(&other.stderr));
    assert!(
        text(&other.stderr).starts_with("p is paused:"),
        "{}",
        text(&other.stderr)
    );
    assert_eq!(claim_files(&world).len(), 1);
    assert_ne!(claim_bytes(&world), before, "the refresh did write");

    // The holder's --steal on its own ticket is a refresh too.
    let own_steal = world.run(&[
        "claim",
        "p",
        "t1",
        "--dir",
        &dir,
        "--session",
        "s1",
        "--steal",
    ]);
    assert_eq!(
        own_steal.status.code(),
        Some(0),
        "{}",
        text(&own_steal.stderr)
    );
    assert!(
        text(&own_steal.stderr).contains("greenlift: refreshed your claim on alpha p t1\n"),
        "{}",
        text(&own_steal.stderr)
    );
}

#[test]
fn an_old_handoff_file_on_a_paused_map_is_refused_not_taken_over() {
    let world = World::new("pause-handoff");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    world.old_handoff("alpha", "p", "t1", "s1");
    world.set_front_matter("alpha", "p", PAUSED_ALPHA_UNTIL_2999);
    let before = claim_bytes(&world);
    let out = world.claim("alpha", "p", "t1", "s1");
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).starts_with("p is paused:"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(claim_bytes(&world), before);
}

#[test]
fn a_holder_whose_claim_is_older_than_the_hold_is_refused_on_a_paused_map() {
    let world = World::new("pause-stale");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    assert_eq!(world.claim("alpha", "p", "t1", "s1").status.code(), Some(0));
    backdate_claims(
        &world,
        greenlift_programme::programme::claim::WORK_HOLD_SECS + 60,
    );
    world.set_front_matter("alpha", "p", PAUSED_ALPHA_UNTIL_2999);
    let out = world.claim("alpha", "p", "t1", "s1");
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).starts_with("p is paused:"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_session_that_ended_is_not_revived_by_a_paused_map() {
    let world = World::new("pause-ended");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    assert_eq!(world.claim("alpha", "p", "t1", "s1").status.code(), Some(0));
    let store = Store::in_state_dir(&world.state);
    store
        .mark_ended("s1", claim::now_unix())
        .expect("tombstone");
    world.set_front_matter("alpha", "p", PAUSED_ALPHA_UNTIL_2999);
    let before = claim_bytes(&world);
    let out = world.claim("alpha", "p", "t1", "s1");
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).starts_with("p is paused:"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(claim_bytes(&world), before);
    assert!(store.ended_at("s1").is_some(), "the tombstone stays");
}

#[test]
fn a_held_ticket_closed_since_gives_the_usage_error_on_a_paused_map() {
    let world = World::new("pause-closed");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    assert_eq!(world.claim("alpha", "p", "t1", "s1").status.code(), Some(0));
    world.set_front_matter("alpha", "p", PAUSED_ALPHA_UNTIL_2999);
    let ticket = world.root.join("alpha/docs/programmes/p/t1.md");
    let closed = std::fs::read_to_string(&ticket)
        .expect("ticket")
        .replace("status = \"open\"", "status = \"closed\"");
    std::fs::write(&ticket, closed).expect("close");
    let out = world.claim("alpha", "p", "t1", "s1");
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("no open ticket"), "{stderr}");
    assert!(!stderr.contains("is paused"), "{stderr}");
}

#[test]
fn an_abandoned_map_gives_its_status_refusal_to_a_holder_not_the_pause_line() {
    let world = World::new("pause-abandoned");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    assert_eq!(world.claim("alpha", "p", "t1", "s1").status.code(), Some(0));
    world.set_front_matter(
        "alpha",
        "p",
        "+++\nstatus = \"abandoned\"\npause = { reason = \"laptop saturated\", until = \"2999-01-01\" }\n+++\n",
    );
    let out = world.claim("alpha", "p", "t1", "s1");
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(8), "{stderr}");
    assert!(!stderr.contains("is paused"), "{stderr}");
}

#[test]
fn a_claim_held_in_another_programme_does_not_pass_a_paused_map() {
    let world = World::new("pause-other");
    world.programme("alpha", "q", &[("t1", "afk", None)]);
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    assert_eq!(world.claim("alpha", "q", "t1", "s1").status.code(), Some(0));
    world.set_front_matter("alpha", "p", PAUSED_ALPHA_UNTIL_2999);
    let before = claim_bytes(&world);
    let out = world.claim("alpha", "p", "t1", "s1");
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).starts_with("p is paused:"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(claim_bytes(&world), before);
}

/// A `greenbelay` first on `PATH` that answers the board with `[]` and logs
/// each `owner` call as `<pwd>|<args>`, exiting `$FAKE_OWNER_EXIT` (f41).
/// Its `owner` branch also prints a refusal with `is held by` and `--steal` on
/// stderr and a marker on stdout, which greenlift must never pass on.
const FAKE_OWNER_SCRIPT: &str = "#!/bin/sh\nif [ \"$1\" = owner ]; then\n  echo \"$(pwd -P)|$*\" >> \"$FAKE_OWNER_LOG\"\n  echo 'FAKE-OWNER-STDOUT'\n  echo 'refused: x is held by y; greenbelay owner claim --steal' >&2\n  exit \"${FAKE_OWNER_EXIT:-0}\"\nfi\necho '[]'\n";

struct FakeOwner {
    bin: PathBuf,
    log: PathBuf,
}

impl FakeOwner {
    fn new(world: &World) -> FakeOwner {
        use std::os::unix::fs::PermissionsExt;
        let bin = world.root.join("ownerbin");
        std::fs::create_dir_all(&bin).expect("fake bin");
        let script = bin.join("greenbelay");
        std::fs::write(&script, FAKE_OWNER_SCRIPT).expect("fake greenbelay");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        FakeOwner {
            bin,
            log: world.root.join("owner-calls.log"),
        }
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// A claim of `id` for `me`, run from the repository, under `host` as
    /// `CLAUDE_CODE_SESSION_ID`, with this fake first on `PATH`.
    fn claim(&self, world: &World, id: &str, host: &str, exit: i32) -> Output {
        let mut command = world.claim_command(None, "p", id, "me");
        command
            .current_dir(world.root.join("alpha"))
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("FAKE_OWNER_LOG", &self.log)
            .env("FAKE_OWNER_EXIT", exit.to_string())
            .env("CLAUDE_CODE_SESSION_ID", host);
        command.output().expect("greenlift runs")
    }
}

#[test]
fn a_claim_of_the_hosts_own_session_records_its_ticket_with_greenbelay_from_its_cwd() {
    let world = one_ticket_world("owner-recorded");
    let fake = FakeOwner::new(&world);
    let out = fake.claim(&world, "t1", "me", 0);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        !stderr.contains("warning") && !stderr.contains('\x1b') && !stderr.contains("--steal"),
        "{stderr}"
    );
    assert!(
        !text(&out.stdout).contains("FAKE-OWNER"),
        "{}",
        text(&out.stdout)
    );
    let cwd = std::fs::canonicalize(world.root.join("alpha")).expect("canonical");
    assert_eq!(
        fake.calls(),
        vec![format!("{}|owner claim --ticket alpha/p/t1", cwd.display())]
    );

    let mut plain = world.claim_command(None, "p", "t2", "me");
    plain.env("CLAUDE_CODE_SESSION_ID", "me");
    let without = plain.output().expect("greenlift runs");
    assert_eq!(text(&out.stdout), text(&without.stdout), "stdout unchanged");

    let again = fake.claim(&world, "t1", "me", 0);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
    assert_eq!(fake.calls().len(), 2, "a refresh records again");
}

#[test]
fn a_claim_for_another_or_an_empty_host_session_never_asks_greenbelay() {
    let world = one_ticket_world("owner-other");
    let fake = FakeOwner::new(&world);
    for (id, host) in [("t1", "other"), ("t2", "")] {
        let out = fake.claim(&world, id, host, 0);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    }
    assert_eq!(fake.calls(), Vec::<String>::new());
}

#[test]
fn without_greenbelay_the_claim_prints_only_its_own_line() {
    let world = one_ticket_world("owner-absent");
    let mut command = world.claim_command(None, "p", "t1", "me");
    command.env("CLAUDE_CODE_SESSION_ID", "me");
    let out = command.output().expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    // The board's own absence line comes first, as before f41; the owner
    // record adds nothing.
    assert_eq!(
        text(&out.stderr),
        "greenlift: could not ask greenbelay board who holds t1: greenbelay is not installed\ngreenlift: claimed alpha p t1\n"
    );
}

#[test]
fn a_greenbelay_refusal_or_failure_warns_once_and_the_claim_still_exits_0() {
    let world = one_ticket_world("owner-refused");
    let fake = FakeOwner::new(&world);
    let held = fake.claim(&world, "t1", "me", 3);
    assert_eq!(held.status.code(), Some(0), "{}", text(&held.stderr));
    let stderr = text(&held.stderr);
    assert!(
        stderr.lines().any(|line| line
            == "greenlift: warning: greenbelay did not record alpha/p/t1: held by another session (exit 3); the greenlift claim stands"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("--steal") && !stderr.contains("is held by"),
        "{stderr}"
    );

    let usage = fake.claim(&world, "t2", "me", 2);
    assert_eq!(usage.status.code(), Some(0));
    assert!(
        !text(&usage.stderr).contains("warning"),
        "{}",
        text(&usage.stderr)
    );

    let failed = fake.claim(&world, "t3", "me", 1);
    assert_eq!(failed.status.code(), Some(0));
    assert!(
        text(&failed.stderr).contains(
            "greenlift: warning: greenbelay did not record alpha/p/t3 (exit 1); the greenlift claim stands"
        ),
        "{}",
        text(&failed.stderr)
    );
    assert_eq!(fake.calls().len(), 3);
}

#[test]
fn a_refused_greenlift_claim_never_asks_greenbelay() {
    let world = one_ticket_world("owner-not-claimed");
    let first = world
        .claim_command(None, "p", "t1", "other")
        .output()
        .expect("greenlift runs");
    assert_eq!(first.status.code(), Some(0), "{}", text(&first.stderr));
    let fake = FakeOwner::new(&world);
    let out = fake.claim(&world, "t1", "me", 0);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert_eq!(fake.calls(), Vec::<String>::new());
}

#[test]
fn a_path_and_a_slug_name_the_same_ticket_claim() {
    let world = World::new("pathslug");
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    let first = world.claim("alpha", "p", "t1", "s1");
    assert_eq!(first.status.code(), Some(0), "{}", text(&first.stderr));
    let files = claim_files(&world);

    // The same session by a path, relative, absolute and with a slash: a refresh of the one claim.
    let absolute = world.root.join("alpha/docs/programmes/p");
    for path in [
        "docs/programmes/p",
        "docs/programmes/p/",
        absolute.to_str().expect("utf8"),
    ] {
        let again = world.claim("alpha", path, "t1", "s1");
        assert_eq!(
            again.status.code(),
            Some(0),
            "{path}: {}",
            text(&again.stderr)
        );
        assert!(
            text(&again.stderr).contains("greenlift: refreshed your claim on alpha p t1\n"),
            "{path}: {}",
            text(&again.stderr)
        );
    }
    // Another session by a path is refused by the slug's claim; no second key appears.
    let other = world.claim("alpha", "docs/programmes/p", "t1", "s2");
    assert_eq!(other.status.code(), Some(3), "{}", text(&other.stderr));
    assert_eq!(claim_files(&world), files);

    // Any other path is a usage error, not a claim under a new key.
    let bad = world.claim("alpha", "elsewhere/p", "t1", "s1");
    assert_eq!(bad.status.code(), Some(2), "{}", text(&bad.stderr));
    assert_eq!(text(&bad.stdout), "");
    assert!(text(&bad.stderr).contains("\"elsewhere/p\" is not a programme slug"));
    assert_eq!(claim_files(&world), files);
}

#[test]
fn claim_and_launch_help_name_the_drive_pass_variable_and_refusal() {
    let world = World::new("drive-pass-help");
    for command in ["claim", "launch"] {
        let out = world.run(&[command, "--help"]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let help = text(&out.stdout);
        assert!(help.contains("GREENLIFT_DRIVE_PASS=1"), "{command}: {help}");
        assert!(help.contains("exit 8"), "{command}: {help}");
        assert!(help.contains("drives"), "{command}: {help}");
        if command == "launch" {
            // clap re-wraps doc comments: collapse the whitespace before matching.
            let flat = help.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(
                flat.contains("without a report, 8 when the map is tick-driven"),
                "launch's exit list leaves out exit 8: {help}"
            );
        }
    }
}

/// Ticket t1 writes `old-name`; the checkout is `new-name` now.
fn renamed_world(tag: &str) -> World {
    let world = one_ticket_world(tag);
    let ticket = world.root.join("alpha/docs/programmes/p/t1.md");
    let body = std::fs::read_to_string(&ticket).expect("ticket");
    std::fs::write(
        &ticket,
        body.replace(
            "blocked_by = []\n",
            "blocked_by = []\nrepos = [\"old-name\"]\n",
        ),
    )
    .expect("repos");
    let renamed = world.root.join("new-name");
    std::fs::create_dir(&renamed).expect("dir");
    git(&renamed, &["init", "-q"]);
    git(
        &renamed,
        &["remote", "add", "origin", "git@host:owner/old-name.git"],
    );
    world
}

#[test]
fn a_renamed_checkout_is_named_by_its_directory_to_the_board_and_the_frontier() {
    let world = renamed_world("renamed");
    let fake = world.fake_board("[]");
    let dir = world.root.join("alpha/docs/programmes/p");
    let dir = dir.to_str().expect("utf8");
    let listed = |expected: &str| {
        let out = world.run(&["frontier", dir, "--no-fetch"]);
        let stdout = text(&out.stdout);
        let row = stdout
            .lines()
            .find(|line| line.starts_with("t1\t"))
            .expect("t1 row");
        assert_eq!(row.split('\t').nth(2), Some(expected), "{row}");
        let out = world.run(&["frontier", dir, "--no-fetch", "--json"]);
        let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
        assert_eq!(rows[0]["repos"], serde_json::json!([expected]));
    };
    let asked = |session: &str, expected: &str| {
        let out = world
            .claim_command(Some(&fake), "p", "t1", session)
            .output()
            .expect("greenlift runs");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let call = format!("board --repo alpha --repo {expected} --ticket alpha:p/t1 --json");
        assert_eq!(fake.calls().last(), Some(&call));
    };
    listed("new-name");
    asked("me", "new-name");

    let twin = world.root.join("twin");
    std::fs::create_dir(&twin).expect("dir");
    git(&twin, &["init", "-q"]);
    git(
        &twin,
        &["remote", "add", "origin", "https://host/owner/old-name"],
    );
    std::fs::remove_dir_all(&world.state).expect("drop the first claim");
    listed("old-name");
    asked("other", "old-name");
}

// --- a refusal names relais state that was not migrated ---

const PAUSED: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\npause = { reason = \"laptop saturated\", until = \"2999-01-01\" }\n+++\n";
const TICK_REFUSAL: &str =
    "greenlift: refused: alpha p t1: p is driven by the tick\nnothing claimed, nothing started\n";
const PAUSE_ADVICE: &str = "next: set `pause` in map.md to drive by hand\n";
const PAUSE_REFUSAL: &str = "p is paused: laptop saturated (until 2999-01-01)\n";

/// A world with one ticket on a map with front matter `block`, and a scratch
/// `HOME` holding a real relais state directory.
fn unmigrated_world(tag: &str, block: &str) -> (World, PathBuf) {
    let world = World::new(tag);
    world.programme("alpha", "p", &[("t1", "afk", None)]);
    world.set_front_matter("alpha", "p", block);
    let home = world.root.join("home");
    std::fs::create_dir_all(home.join(".local/state/relais")).expect("relais state");
    (world, home)
}

fn unmigrated_lines(home: &Path) -> String {
    let state = home.join(".local/state");
    format!(
        "claims are read from {}\nrelais state is also at {}\na claim made there is not seen here\nonce the relais state is migrated, retry this command\nnext: greenlift migrate --dry-run\n",
        state.join("greenlift").display(),
        state.join("relais").display()
    )
}

/// A hand claim of `alpha p t1` with `HOME` at `home`, and `state_dir` as
/// `GREENLIFT_STATE_DIR` when given: its stderr, having exited 8 with an
/// empty stdout.
fn refused_from_home(world: &World, home: &Path, state_dir: Option<&Path>) -> String {
    let dir = world.root.join("alpha");
    let mut command = world.command(&[
        "claim",
        "p",
        "t1",
        "--dir",
        dir.to_str().expect("utf8"),
        "--session",
        "aaaaaaaa-session",
    ]);
    command.env("HOME", home).env_remove("GREENLIFT_STATE_DIR");
    if let Some(state_dir) = state_dir {
        command.env("GREENLIFT_STATE_DIR", state_dir);
    }
    let out = command.output().expect("greenlift runs");
    assert_eq!(out.status.code(), Some(8), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    text(&out.stderr)
}

#[test]
fn a_refusal_names_relais_state_that_was_not_migrated() {
    for (kind, block, refusal) in [
        ("tick", APPROVED, TICK_REFUSAL),
        ("pause", PAUSED, PAUSE_REFUSAL),
    ] {
        for greenlift_exists in [true, false] {
            let tag = format!("unmigrated-{kind}-{greenlift_exists}");
            let (world, home) = unmigrated_world(&tag, block);
            let greenlift = home.join(".local/state/greenlift");
            if greenlift_exists {
                std::fs::create_dir_all(&greenlift).expect("greenlift state");
            }
            let stderr = refused_from_home(&world, &home, None);
            assert_eq!(stderr, format!("{refusal}{}", unmigrated_lines(&home)));
            if !greenlift_exists {
                assert!(!greenlift.exists(), "the refusal created {greenlift:?}");
            }
        }
    }
}

#[test]
fn a_symlinked_relais_or_a_state_override_leaves_each_refusal_as_it_was() {
    let tick = format!("{TICK_REFUSAL}{PAUSE_ADVICE}");
    for (kind, block, before) in [
        ("tick", APPROVED, tick.as_str()),
        ("pause", PAUSED, PAUSE_REFUSAL),
    ] {
        let (world, home) = unmigrated_world(&format!("override-{kind}"), block);
        let state_dir = home.join(".local/state/greenlift");
        assert_eq!(
            refused_from_home(&world, &home, Some(&state_dir)),
            before,
            "override"
        );

        let relais = home.join(".local/state/relais");
        let elsewhere = home.join("elsewhere");
        std::fs::rename(&relais, &elsewhere).expect("move");
        std::os::unix::fs::symlink(&elsewhere, &relais).expect("symlink");
        assert_eq!(
            refused_from_home(&world, &home, None),
            before,
            "symlinked relais"
        );
    }
}

#[test]
fn a_held_ticket_keeps_its_rearm_line_beside_unmigrated_relais_state() {
    let (world, home) = unmigrated_world("unmigrated-held", APPROVED);
    let state = home.join(".local/state/greenlift");
    let key = world.claim_key("alpha", "p");
    let drive = greenlift_programme::programme::drive::programme_dir(&state, &key.repo_key, "p");
    std::fs::create_dir_all(&drive).expect("drive dir");
    std::fs::write(
        drive.join("events.json"),
        r#"{"events":{"k":{"session":"00000000-0000-4000-8000-0000000000ef","state":"started","kind":"held","ticket":"t1","started_at":1000,"pid":null,"process_start":null,"attempts":3,"failed_said":true,"emitted":true}}}"#,
    )
    .expect("events");
    let stderr = refused_from_home(&world, &home, None);
    assert!(
        stderr.starts_with(&format!(
            "{TICK_REFUSAL}{}next: greenlift programme rearm ",
            unmigrated_lines(&home)
        )),
        "{stderr}"
    );
    assert!(stderr.contains(" --held --ticket t1\n"), "{stderr}");
    assert!(!stderr.contains(PAUSE_ADVICE), "{stderr}");
}

// --- unmigrated relais state: a pass starts nothing ---

/// Every entry under `dir`, with a file's bytes or a symlink's target.
fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("dir") {
        let path = entry.expect("entry").path();
        let kind = std::fs::symlink_metadata(&path).expect("meta").file_type();
        if kind.is_dir() {
            found.extend(tree(&path));
            found.push((path, Vec::new()));
        } else if kind.is_symlink() {
            let target = std::fs::read_link(&path).expect("link");
            found.push((path, target.into_os_string().into_encoded_bytes()));
        } else {
            let bytes = std::fs::read(&path).expect("file");
            found.push((path, bytes));
        }
    }
    found.sort();
    found
}

/// An approved map with a claimed ticket and a ready one, its claim in a
/// real `~/.local/state/relais`, and a `claude` on `PATH` that logs calls.
struct Unmigrated {
    world: World,
    home: PathBuf,
    bin: PathBuf,
}

impl Unmigrated {
    fn new(tag: &str) -> Self {
        let mut world = World::new(tag);
        world.programme("alpha", "p", &[("t1", "afk", None), ("t2", "afk", None)]);
        world.set_front_matter("alpha", "p", APPROVED);
        git(&world.root.join("alpha"), &["add", "docs"]);
        git(&world.root.join("alpha"), &["commit", "-q", "-m", "map"]);
        // A pass reads the map from a ref, so origin holds it.
        let origin = world.root.join("origin.git");
        std::fs::create_dir_all(&origin).expect("origin dir");
        git(&origin, &["init", "-q", "--bare", "-b", "main"]);
        let alpha = world.root.join("alpha");
        let url = origin.to_str().expect("utf8");
        git(&alpha, &["remote", "add", "origin", url]);
        git(&alpha, &["push", "-q", "origin", "HEAD:main"]);
        git(&alpha, &["fetch", "-q", "origin"]);
        git(&alpha, &["remote", "set-head", "origin", "main"]);
        let home = world.root.join("home");
        world.state = home.join(".local/state/relais");
        let out = world.pass_claim("alpha", "p", "t1", "aaaaaaaa-session");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let bin = world.root.join("fakebin");
        std::fs::create_dir_all(&bin).expect("fake bin");
        let script = bin.join("claude");
        std::fs::write(&script, "#!/bin/sh\necho \"$@\" >>\"$0.calls\"\n").expect("fake claude");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");
        Unmigrated { world, home, bin }
    }

    fn greenlift_state(&self) -> PathBuf {
        self.home.join(".local/state/greenlift")
    }

    /// `greenlift programme <args> --root <world>` with no state override.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = self.world.command(args);
        let path = std::env::var("PATH").unwrap_or_default();
        command
            .arg("--root")
            .arg(&self.world.root)
            .env_remove("GREENLIFT_STATE_DIR")
            .env("HOME", &self.home)
            // Its own slot pool, with room beside the claimed ticket.
            .env("GREENGATE_HOST_SLOTS", "4")
            .env("GREENHARNESS_SLOT_DIR", self.world.root.join("slots"))
            .env("PATH", format!("{}:{path}", self.bin.display()));
        command
    }

    /// A `watch/launchd.err` one byte over the 1 MiB cap: its path and bytes.
    fn oversized_launchd_log(&self) -> (PathBuf, Vec<u8>) {
        let watch = self.greenlift_state().join("watch");
        std::fs::create_dir_all(&watch).expect("watch");
        let log = watch.join("launchd.err");
        let bytes = vec![b'x'; (1 << 20) + 1];
        std::fs::write(&log, &bytes).expect("log");
        (log, bytes)
    }

    fn assert_refused(&self) {
        let passes: [(&str, &[&str]); 5] = [
            ("tick", &["tick"]),
            ("tick", &["tick", "--quiet"]),
            ("tick", &["tick", "--dry-run"]),
            ("drive", &["drive", "--all"]),
            ("drive", &["drive", "--all", "--dry-run"]),
        ];
        let state = self.greenlift_state();
        let relais = self.home.join(".local/state/relais");
        for (pass, args) in passes {
            let before = tree(&self.world.root);
            let out = self.command(args).output().expect("greenlift runs");
            let err = text(&out.stderr);
            assert_eq!(out.status.code(), Some(3), "{args:?}: {err}");
            assert_eq!(text(&out.stdout), "", "{args:?}");
            assert_eq!(
                err,
                format!(
                    "greenlift: refused: programme {pass}: relais state is not migrated; \
                     nothing started\n\
                     claims are read from {}\n\
                     relais state is also at {}\n\
                     a claim made there is not seen here\n\
                     once the relais state is migrated, retry this command\n\
                     next: greenlift migrate --dry-run\n",
                    state.display(),
                    relais.display()
                ),
                "{args:?}"
            );
            assert_eq!(tree(&self.world.root), before, "{args:?} wrote");
            assert!(!self.bin.join("claude.calls").exists(), "{args:?} launched");
        }
    }

    fn assert_runs(&self, mut command: Command) {
        let out = command.output().expect("greenlift runs");
        let said = format!("{}{}", text(&out.stdout), text(&out.stderr));
        assert_ne!(out.status.code(), Some(3), "{said}");
        assert!(!said.contains("not migrated"), "{said}");
        assert!(said.contains("t2"), "{said}");
    }
}

#[test]
fn a_tick_or_drive_on_unmigrated_state_is_refused_and_writes_nothing() {
    let absent = Unmigrated::new("unmigrated-absent");
    absent.assert_refused();
    assert!(!absent.greenlift_state().exists());

    let empty = Unmigrated::new("unmigrated-empty");
    std::fs::create_dir_all(empty.greenlift_state()).expect("state");
    empty.assert_refused();
    assert!(tree(&empty.greenlift_state()).is_empty());

    let mut both = Unmigrated::new("unmigrated-both");
    both.world.state = both.greenlift_state();
    let out = both
        .world
        .pass_claim("alpha", "p", "t2", "bbbbbbbb-session");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    both.assert_refused();
}

#[test]
fn a_refused_tick_caps_an_oversized_launchd_log() {
    let world = Unmigrated::new("unmigrated-log");
    let (log, _) = world.oversized_launchd_log();
    let out = world.command(&["tick"]).output().expect("greenlift runs");
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert_eq!(std::fs::metadata(&log).expect("log").len(), 0);
}

#[test]
fn a_refused_dry_run_leaves_an_oversized_launchd_log() {
    let world = Unmigrated::new("unmigrated-log-dry");
    let (log, written) = world.oversized_launchd_log();
    for args in [&["tick", "--dry-run"][..], &["drive", "--all", "--dry-run"]] {
        let out = world.command(args).output().expect("greenlift runs");
        assert_eq!(
            out.status.code(),
            Some(3),
            "{args:?}: {}",
            text(&out.stderr)
        );
        // Not `assert_eq!`, which would print the whole log.
        let kept = std::fs::read(&log).expect("log") == written;
        assert!(kept, "{args:?} changed the log");
    }
}

#[test]
fn doctor_names_the_migration_instead_of_a_restart() {
    let world = Unmigrated::new("unmigrated-doctor");
    let mut command = Command::new(env!("CARGO_BIN_EXE_greenlift"));
    command
        .arg("doctor")
        .current_dir(world.world.root.join("alpha"))
        .env_remove("GREENLIFT_STATE_DIR")
        .env("HOME", &world.home)
        .env("GREENLIFT_PROGRAMME_ROOT", &world.world.root);
    let out = command.output().expect("greenlift runs");
    let said = text(&out.stdout);
    assert!(said.contains("refuses unmigrated relais state"), "{said}");
    assert!(said.contains("next: greenlift migrate --dry-run"), "{said}");
}

#[test]
fn a_migrated_or_overridden_state_is_not_refused() {
    let linked = Unmigrated::new("unmigrated-linked");
    let relais = linked.home.join(".local/state/relais");
    std::fs::rename(&relais, linked.greenlift_state()).expect("move");
    std::os::unix::fs::symlink(linked.greenlift_state(), &relais).expect("link");
    linked.assert_runs(linked.command(&["tick", "--dry-run"]));
    linked.assert_runs(linked.command(&["drive", "--all", "--dry-run"]));

    let named = Unmigrated::new("unmigrated-override");
    for args in [&["tick", "--dry-run"][..], &["drive", "--all", "--dry-run"]] {
        let mut command = named.command(args);
        command.env("GREENLIFT_STATE_DIR", &named.world.state);
        named.assert_runs(command);
    }
}

// --- every line of a listed or resolution note is headed ---

/// A world with one programme and a linked worktree of `alpha` whose directory
/// name holds a newline; the second value is that worktree, resolved.
fn newline_worktree(tag: &str) -> (World, PathBuf) {
    let world = one_ticket_world(tag);
    let alpha = world.root.join("alpha");
    git(&alpha, &["add", "-A"]);
    git(&alpha, &["commit", "-q", "-m", "programme"]);
    let linked = world.root.join("wt\ntail");
    git(
        &alpha,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            linked.to_str().expect("utf8"),
        ],
    );
    let linked = std::fs::canonicalize(linked).expect("worktree");
    (world, linked)
}

#[test]
fn each_command_that_lists_maps_heads_every_line_of_a_skipped_note() {
    let (world, linked) = newline_worktree("note-skipped");
    std::fs::write(linked.join(".git"), "broken\n").expect("break");
    let root = std::fs::canonicalize(&world.root).expect("root");
    let path = linked.to_str().expect("utf8");
    let (head, tail) = path.split_once('\n').expect("newline");
    let note = [
        format!("greenlift: {head}"),
        format!(
            "greenlift: {tail}: git failed in {head}\\n{tail}: \
             exit 128: fatal: invalid gitfile format: {head}"
        ),
        format!("greenlift: {tail}/.git; skipped"),
    ];
    let root_arg = root.to_str().expect("utf8");
    let listed: &[&[&str]] = &[
        &["stranded", "--root", root_arg, "--dry-run", "--quiet"],
        &["list", "--root", root_arg, "--no-fetch"],
        &["next", "--root", root_arg, "--session", "me"],
        &["reap", "--all", "--root", root_arg, "--dry-run"],
        &["waits", "refresh", "--all", "--no-fetch"],
    ];
    for args in listed {
        let out = world
            .command(args)
            .env("GREENLIFT_PROGRAMME_ROOT", &root)
            .output()
            .expect("greenlift runs");
        let mut expected = note.to_vec();
        if args[0] == "waits" {
            expected[0] = format!("greenlift: {}: {head}", root.join("alpha").display());
            expected.push("no open ticket waits on an outside release".to_string());
        }
        let stderr = text(&out.stderr);
        let said: Vec<&str> = stderr
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        assert_eq!(said, expected, "{args:?}");
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        let stdout = text(&out.stdout);
        match args[0] {
            "list" => assert_eq!(
                stdout,
                format!(
                    "{}\tShip it.\topen 3 frontier 3 closed 0\tworking-tree\tlegacy\n",
                    root.join("alpha/docs/programmes/p/map.md").display()
                )
            ),
            "next" => assert_eq!(stdout, "alpha p drive\tt1 t2 t3\n"),
            "stranded" => assert_eq!(
                stdout,
                "stranded: no branch.\nBranches older than 14 days are not read.\n"
            ),
            "reap" => assert_eq!(stdout, "reap: 0 removed (0.0 GiB freed), 0 kept\n"),
            _ => assert_eq!(stdout, "", "{args:?}"),
        }
    }
}

#[test]
fn frontier_heads_every_line_of_its_set_aside_note() {
    let (world, linked) = newline_worktree("note-aside");
    let alpha = world.root.join("alpha");
    let origin = world.root.join("origin.git");
    git(&world.root, &["init", "-q", "--bare", "origin.git"]);
    git(
        &alpha,
        &["remote", "add", "origin", origin.to_str().expect("utf8")],
    );
    git(&alpha, &["push", "-q", "origin", "HEAD:main"]);
    git(&alpha, &["fetch", "-q", "origin"]);
    let dir = linked.join("docs/programmes/p");
    let edited = std::fs::File::options()
        .append(true)
        .open(dir.join("t1.md"))
        .expect("ticket");
    std::io::Write::write_all(&mut &edited, b"\nAn old edit.\n").expect("edit");
    edited
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(946_684_800))
        .expect("backdate");

    let dir = dir.to_str().expect("utf8");
    let (head, tail) = dir.split_once('\n').expect("newline");
    let out = world.run(&["frontier", dir, "--no-fetch"]);
    let stderr = text(&out.stderr);
    let said: Vec<&str> = stderr
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(
        said,
        [
            format!("greenlift: {head}"),
            format!(
                "greenlift: {tail}: local work older than origin/main's last change; \
                 reading origin/main (commit or edit the files to read yours)"
            ),
        ]
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        text(&out.stdout),
        "t1\ttask/afk\talpha\tt1\nt2\ttask/afk\talpha\tt2\nt3\ttask/afk\talpha\tt3\n"
    );
}

#[test]
fn frontier_heads_every_line_of_its_origin_view_note() {
    let world = one_ticket_world("note-origin-view");
    let alpha = std::fs::canonicalize(world.root.join("alpha")).expect("alpha");
    git(&alpha, &["add", "-A"]);
    git(&alpha, &["commit", "-q", "-m", "programme"]);
    git(&alpha, &["remote", "add", "origin", "/nonexistent/origin"]);
    git(&alpha, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let found = git_command(&alpha)
        .args(["rev-parse", "origin/main:docs/programmes"])
        .output()
        .expect("git runs");
    assert!(found.status.success(), "{}", text(&found.stderr));
    let tree = text(&found.stdout).trim().to_string();
    // HEAD moves to a sibling commit with its own trees, so git reads the
    // checkout and fails on origin's commit alone.
    std::fs::write(alpha.join("docs/programmes/p/notes.txt"), "local\n").expect("file");
    git(&alpha, &["add", "-A"]);
    git(&alpha, &["commit", "-q", "--amend", "-m", "local"]);
    let (fan, rest) = tree.split_at(2);
    let object = alpha.join(".git/objects").join(fan).join(rest);
    std::fs::remove_file(&object).expect("a loose object");
    std::fs::write(&object, "").expect("empty it");

    let dir = alpha.join("docs/programmes/p");
    let out = world.run(&["frontier", dir.to_str().expect("utf8"), "--no-fetch"]);
    let stderr = text(&out.stderr);
    let said: Vec<&str> = stderr.lines().collect();
    assert!(said.len() > 1, "git's error spans lines: {stderr}");
    for line in &said {
        assert!(line.starts_with("greenlift: "), "{line:?} in {stderr}");
    }
    let repo = alpha.display();
    // git's exit status differs between versions: 128, or 1 for Apple's 2.50.
    let head = format!("greenlift: {repo}: git failed in {repo}: exit ");
    assert!(said[0].starts_with(&head), "{stderr}");
    assert!(
        said[said.len() - 1].ends_with("; reading the files instead"),
        "{stderr}"
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        text(&out.stdout),
        "t1\ttask/afk\talpha\tt1\nt2\ttask/afk\talpha\tt2\nt3\ttask/afk\talpha\tt3\n"
    );
}
