//! Repositories cloned on demand (t71), through the real binary: a removed
//! repository comes back before a ticket needs it, and one that cannot come
//! back holds only its own ticket.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use greenlift_core::git::git_command;
use greenlift_core::procs::LockFile;
use greenlift_core::test_support::{shell_script, short_temp_dir, TempDir};
use greenlift_programme::programme::repos::{Entry, Removed, Repos};

mod pty;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");
const APPROVED: &str =
    "+++\nstatus = \"approved\"\napproved = \"2026-12-06\"\n+++\n# Demo\n\n## Destination\n\nShip it.\n";
/// Every session answers at once that it is done.
const FAKE: &str = r#"#!/bin/sh
prev=""
for a in "$@"; do
  if [ "$prev" = "--session-id" ]; then sid="$a"; fi
  prev="$a"
done
printf '{"type":"result","is_error":false,"session_id":"%s","result":"DONE 1"}\n' "$sid"
"#;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_command(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args([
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
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn ticket(more: &str) -> String {
    format!(
        "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = []\n{more}+++\n# T\n\n## Question\n\nWhich?\n"
    )
}

struct World {
    _scratch: TempDir,
    base: PathBuf,
    root: PathBuf,
}

impl World {
    fn new(tag: &str) -> Self {
        let scratch = short_temp_dir(&format!("repos-{tag}"));
        let base = std::fs::canonicalize(&*scratch).expect("canonical");
        for sub in ["root", "state", "config", "slots", "bin"] {
            std::fs::create_dir_all(base.join(sub)).expect("dir");
        }
        let mode = std::fs::Permissions::from_mode;
        std::fs::set_permissions(base.join("slots"), mode(0o700)).expect("mode");
        std::fs::write(base.join("bin/claude"), FAKE).expect("fake");
        std::fs::set_permissions(base.join("bin/claude"), mode(0o755)).expect("mode");
        Self {
            root: base.join("root"),
            base,
            _scratch: scratch,
        }
    }

    /// `<root>/<name>` with these files of programme `p`, and its origin.
    fn repository(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let origin = self.origin(name);
        let origin = origin.to_string_lossy();
        git(&self.base, &["init", "-q", "--bare", "-b", "main", &origin]);
        git(&self.root, &["clone", "-q", &origin, name]);
        let path = self.root.join(name);
        git(&path, &["checkout", "-q", "-B", "main"]);
        std::fs::write(path.join("README.md"), name).expect("write");
        commit_and_push(&path, files);
        git(&path, &["remote", "set-head", "origin", "main"]);
        path
    }

    fn origin(&self, name: &str) -> PathBuf {
        self.base.join(format!("{name}.git"))
    }

    fn repos(&self) -> Repos {
        Repos::in_state_dir(&self.base.join("state"))
    }

    /// Takes the checkout away, recorded as a removal at its origin's head.
    fn remove(&self, name: &str, programmes: &[&str]) {
        let path = self.root.join(name);
        let entry = Entry {
            origin: self.origin(name).to_string_lossy().into_owned(),
            removed: Some(Removed {
                at: 1,
                head: git(&path, &["rev-parse", "HEAD"]),
                programmes: programmes.iter().map(ToString::to_string).collect(),
                ..Removed::default()
            }),
            failure: None,
        };
        self.repos()
            .update(|repos| repos.insert(path.clone(), entry))
            .expect("listed");
        std::fs::remove_dir_all(&path).expect("remove");
    }

    /// Commits to origin from another machine's clone.
    fn push_elsewhere(&self, name: &str, files: &[(&str, &str)]) {
        let other = self.base.join(format!("{name}-elsewhere"));
        git(
            &self.base,
            &[
                "clone",
                "-q",
                &self.origin(name).to_string_lossy(),
                &other.to_string_lossy(),
            ],
        );
        commit_and_push(&other, files);
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        said(self.command(args).output().expect("greenlift runs"))
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = self.greenlift();
        command.arg("programme").args(args);
        command
    }

    fn greenlift(&self) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_") || name.starts_with("CLAUDE") {
                command.env_remove(&key);
            }
        }
        let path = std::env::var("PATH").unwrap_or_default();
        command
            .current_dir(&self.base)
            .env("GREENLIFT_HERDR", "off")
            .env("PATH", format!("{}/bin:{path}", self.base.display()))
            .env("GREENLIFT_PROGRAMME_ROOT", &self.root)
            .env("GREENLIFT_STATE_DIR", self.base.join("state"))
            .env("GREENLIFT_CONFIG_DIR", self.base.join("config"))
            .env("GREENLIFT_DISK_FLOOR_GIB", "1")
            .env("GREENGATE_HOST_SLOTS", "4")
            .env("GREENHARNESS_SLOT_DIR", self.base.join("slots"));
        command
    }
}

fn said(out: Output) -> (i32, String, String) {
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn commit_and_push(path: &Path, files: &[(&str, &str)]) {
    let dir = path.join("docs/programmes/p");
    for (name, text) in files {
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join(format!("{name}.md")), text).expect("write");
    }
    git(path, &["add", "."]);
    git(path, &["commit", "-q", "-m", "change"]);
    git(path, &["push", "-q", "origin", "HEAD:main"]);
}

#[test]
fn a_ticket_that_names_a_removed_repository_starts_after_its_clone() {
    let world = World::new("named");
    world.repository(
        "alpha",
        &[
            ("map", APPROVED),
            ("t1", &ticket("repos = [\"alpha\", \"beta\"]\n")),
        ],
    );
    let beta = world.repository("beta", &[]);
    world.remove("beta", &[]);

    let (_, stdout, stderr) = world.run(&["drive", "--all", "--dry-run"]);
    assert!(stdout.contains("would clone beta"), "{stdout}{stderr}");
    assert!(!beta.exists());

    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("launched t1"), "{stdout}{stderr}");
    assert!(stderr.contains("cloning beta"), "{stderr}");
    assert!(beta.join("README.md").exists());
    // The list was written with its lock free: no wait is said.
    assert!(
        !stderr.contains("the list of repositories is in use"),
        "{stderr}"
    );
}

#[test]
fn a_dead_origin_skips_its_own_ticket_and_starts_the_other() {
    let world = World::new("dead");
    world.repository(
        "alpha",
        &[
            ("map", APPROVED),
            ("t1", &ticket("repos = [\"beta\"]\n")),
            ("t2", &ticket("")),
        ],
    );
    world.repository("beta", &[]);
    world.remove("beta", &[]);
    std::fs::rename(world.origin("beta"), world.base.join("gone")).expect("rename");

    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(stdout.contains("launched t2"), "{stdout}");
    assert!(!stdout.contains("claimed t1"), "{stdout}");
    assert!(
        stderr.contains("skipped t1: clone of beta failed: ")
            && stderr.contains("; retry: greenlift programme repos clone beta"),
        "{stderr}"
    );

    // The next pass waits its turn, which is no failure of its own.
    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(
        stderr.contains("clone of beta waits: ") && stderr.contains("(next try in "),
        "{stderr}"
    );
    assert!(!stderr.contains("cloning beta"), "{stderr}");
}

#[test]
fn a_removed_repository_is_driven_again_once_its_origin_moves() {
    let world = World::new("moved");
    let proposed = APPROVED.replace("approved\"\napproved = \"2026-12-06\"", "proposed\"");
    let alpha = world.repository("alpha", &[("map", &proposed), ("t1", &ticket(""))]);
    world.remove("alpha", &["p"]);

    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(!alpha.exists(), "origin did not move: {stderr}");
    let root = world.root.to_string_lossy().into_owned();
    let (_, _, stderr) = world.run(&["list", "--no-fetch", "--root", &root]);
    assert!(
        stderr.contains(
            "alpha is not on disk (programmes: p); bring it back: greenlift programme repos clone alpha"
        ),
        "{stderr}"
    );
    let (code, _, stderr) = world.run(&["bump", "alpha:p/t1", "--why", "now", "--root", &root]);
    assert_ne!(code, 0);
    assert!(
        stderr.contains("greenlift programme repos clone alpha"),
        "{stderr}"
    );

    world.push_elsewhere("alpha", &[("map", APPROVED)]);
    // Asked again only after five minutes.
    let (_, _, stderr) = world.run(&["drive", "--all"]);
    assert!(!alpha.exists(), "{stderr}");
    world
        .repos()
        .update(|repos| {
            let removed = repos
                .get_mut(&alpha)
                .and_then(|entry| entry.removed.as_mut());
            removed.expect("removed").asked = 0;
        })
        .expect("listed");
    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("alpha/p: launched t1"), "{stdout}{stderr}");
}

#[test]
fn a_ticket_that_came_due_brings_its_repository_back() {
    let world = World::new("due");
    let alpha = world.repository(
        "alpha",
        &[("map", APPROVED), ("t1", &ticket("due = \"2026-12-01\"\n"))],
    );
    world.remove("alpha", &["p"]);
    world
        .repos()
        .update(|repos| {
            let removed = repos
                .get_mut(&alpha)
                .and_then(|entry| entry.removed.as_mut());
            removed.expect("removed").wake = "2026-12-01".parse().ok();
        })
        .expect("listed");
    // Under --json the note goes to stderr, with one newline and no blank line.
    let (_, stdout, stderr) = world.run(&["drive", "--all", "--dry-run", "--json"]);
    assert!(!stdout.contains("would clone"), "{stdout}");
    assert!(stderr.contains("would clone alpha\n"), "{stderr}");
    assert!(!stderr.contains("\n\n"), "{stderr}");
    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("alpha/p: launched t1"), "{stdout}{stderr}");
}

#[test]
fn a_repository_in_use_elsewhere_skips_the_ticket_without_a_failure() {
    let world = World::new("busy");
    let alpha = world.repository("alpha", &[("map", APPROVED), ("t1", &ticket(""))]);
    let held = world.repos().hold(&alpha).expect("lock").expect("free");
    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("skipped t1: "), "{stdout}{stderr}");
    drop(held);
    let (_, stdout, _) = world.run(&["drive", "--all"]);
    assert!(stdout.contains("launched t1"), "{stdout}");
}

#[test]
fn a_hand_launch_brings_the_repository_back_or_claims_nothing() {
    let world = World::new("launch");
    let alpha = world.repository(
        "alpha",
        &[
            ("map", "# Demo\n\n## Destination\n\nShip it.\n"),
            ("t1", &ticket("repos = [\"beta\"]\n")),
        ],
    );
    let beta = world.repository("beta", &[]);
    world.remove("beta", &[]);
    let dir = alpha.join("docs/programmes/p");
    let dir = dir.to_string_lossy();
    let driver = "0a000000-0000-4000-8000-000000000001";
    let (code, _, stderr) = world.run(&["claim", "p", "t1", "--dir", &dir, "--session", driver]);
    assert_eq!(code, 0, "{stderr}");
    let launch = ["launch", "p", "t1", "--dir", &dir, "--driver", driver];
    std::fs::rename(world.origin("beta"), world.base.join("gone")).expect("rename");
    let (code, _, stderr) = world.run(&launch);
    assert_eq!(code, 1, "{stderr}");
    assert!(
        stderr.contains("t1 not launched: clone of beta failed"),
        "{stderr}"
    );
    std::fs::rename(world.base.join("gone"), world.origin("beta")).expect("rename");
    // A person who asks again does not wait ten minutes.
    let (code, stdout, stderr) = world.run(&launch);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(beta.exists());
}

#[test]
fn repos_lists_and_clones_by_hand() {
    let world = World::new("hand");
    let alpha = world.repository("alpha", &[("map", APPROVED)]);
    world.remove("alpha", &["p"]);
    let (code, stdout, _) = world.run(&["repos"]);
    assert_eq!(code, 0);
    assert_eq!(
        stdout,
        format!(
            "alpha removed\n  origin: {}\n  programmes: p\n  bring it back: greenlift programme repos clone alpha --root {}\n",
            world.origin("alpha").display(),
            world.root.display()
        )
    );
    for refused in [
        ["repos", "clone", "nope"].as_slice(),
        &["repos", "--json", "clone", "alpha"],
    ] {
        let (code, _, stderr) = world.run(refused);
        assert_eq!(code, 2, "{stderr}");
    }
    std::fs::write(&alpha, "a file").expect("write");
    let (code, _, stderr) = world.run(&["repos", "clone", "alpha"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("in the way"), "{stderr}");
    std::fs::remove_file(&alpha).expect("remove");
    for said in ["cloned alpha", "alpha is already there"] {
        let (code, stdout, stderr) = world.run(&["repos", "clone", "alpha"]);
        assert_eq!(code, 0, "{stderr}");
        assert!(stdout.starts_with(said), "{stdout}");
    }
    let (_, stdout, _) = world.run(&["repos", "--json"]);
    let rows: serde_json::Value = serde_json::from_str(&stdout).expect("json");
    assert_eq!(rows[0]["state"], "present");
    assert_eq!(rows[0]["programmes"][0], "p");
    // Deleted by hand: greenlift still knows where it came from.
    std::fs::remove_dir_all(&alpha).expect("remove");
    let (code, _, stderr) = world.run(&["repos", "clone", "alpha"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(alpha.exists());
}

#[test]
fn what_a_kill_left_is_repaired_and_never_driven() {
    let world = World::new("kill");
    let alpha = world.repository("alpha", &[("map", APPROVED), ("t1", &ticket(""))]);
    std::fs::rename(&alpha, world.root.join(".greenlift-removing-alpha")).expect("rename");
    let half = world
        .root
        .join(".greenlift-cloning-gamma/docs/programmes/p");
    std::fs::create_dir_all(&half).expect("dir");
    std::fs::write(half.join("map.md"), APPROVED).expect("write");
    git(
        &world.root.join(".greenlift-cloning-gamma"),
        &["init", "-q", "-b", "main"],
    );
    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stderr.contains("put back "), "{stderr}");
    assert!(stdout.contains("alpha/p: launched t1"), "{stdout}");
    assert!(!stdout.contains("gamma"), "{stdout}");
}

/// The directory was renamed, so only its origin carries the written name.
#[test]
fn a_removed_repository_is_found_by_the_name_of_its_origin() {
    let world = World::new("renamed");
    let map = APPROVED;
    let t1 = ticket("repos = [\"beta\"]\n");
    world.repository("alpha", &[("map", map), ("t1", &t1)]);
    let beta = world.repository("beta", &[]);
    let local = world.root.join("beta-local");
    std::fs::rename(&beta, &local).expect("rename");
    let entry = Entry {
        origin: world.origin("beta").to_string_lossy().into_owned(),
        removed: Some(Removed::default()),
        failure: None,
    };
    world
        .repos()
        .update(|repos| repos.insert(local.clone(), entry))
        .expect("listed");
    std::fs::remove_dir_all(&local).expect("remove");
    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("launched t1"), "{stdout}{stderr}");
    assert!(local.exists() && !beta.exists(), "{stderr}");
}

#[test]
fn a_pause_on_a_ticket_of_a_removed_repository_still_lifts() {
    let world = World::new("pause");
    let paused = APPROVED.replace(
        "\n+++\n# Demo",
        "\npause = { reason = \"later\", until = \"beta:p/t9\" }\n+++\n# Demo",
    );
    world.repository("alpha", &[("map", &paused), ("t1", &ticket(""))]);
    let closed = ticket("").replace("\"open\"", "\"closed\"") + "\n## Resolution\n\nDone.\n";
    let beta = world.repository("beta", &[("map", APPROVED), ("t9", &closed)]);
    world.remove("beta", &["p"]);
    let root = world.root.to_string_lossy().into_owned();
    let (_, stdout, stderr) = world.run(&["list", "--no-fetch", "--root", &root]);
    assert!(
        (stdout.clone() + &stderr).contains("beta is not on disk"),
        "{stdout}{stderr}"
    );
    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(beta.exists(), "{stderr}");
    assert!(stdout.contains("alpha/p: launched t1"), "{stdout}{stderr}");
}

/// An `ssh` that never answers: git would run on after an interrupted greenlift.
#[test]
fn a_stop_during_a_clone_ends_git_and_leaves_nothing() {
    let world = World::new("sigint");
    let alpha = world.repository("alpha", &[]);
    world.remove("alpha", &[]);
    world
        .repos()
        .update(|repos| {
            repos.get_mut(&alpha).expect("listed").origin = "git@nowhere.invalid:a.git".into();
        })
        .expect("listed");
    let ssh = world.base.join("bin/ssh");
    let started = world.base.join("ssh.pid");
    let script = format!(
        "#!/bin/sh\necho $$ > '{}'\nexec sleep 60\n",
        started.display()
    );
    std::fs::write(&ssh, script).expect("write");
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).expect("mode");

    let child = world
        .command(&["repos", "clone", "alpha"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("greenlift runs");
    let waiting = std::time::Instant::now();
    let pid = loop {
        let read = std::fs::read_to_string(&started).unwrap_or_default();
        if let Ok(pid) = read.trim().parse::<u32>() {
            break pid;
        }
        assert!(waiting.elapsed().as_secs() < 60, "ssh never started");
        std::thread::yield_now();
    };
    // Not INT: a test run in the background inherits it ignored.
    let signalled = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .expect("kill runs");
    assert!(signalled.success());
    let (code, _, stderr) = said(child.wait_with_output().expect("ends"));
    assert_eq!(code, 143, "{stderr}");
    assert!(
        stderr.contains("interrupted; alpha was not cloned"),
        "{stderr}"
    );
    let ended = std::time::Instant::now();
    while greenlift_core::procs::alive(pid) {
        assert!(ended.elapsed().as_secs() < 10, "git's ssh runs on");
        std::thread::yield_now();
    }
    assert!(!alpha.exists() && !world.root.join(".greenlift-cloning-alpha").exists());
    let entry = world.repos().read().expect("read").remove(&alpha);
    assert_eq!(entry.expect("listed").failure, None, "a stop is no failure");
}

#[test]
fn an_origin_that_answers_again_ends_its_row_of_failures() {
    let world = World::new("again");
    let alpha = world.repository("alpha", &[("map", APPROVED)]);
    world.remove("alpha", &["p"]);
    let gone = world.base.join("gone");
    std::fs::rename(world.origin("alpha"), &gone).expect("rename");
    let failure = || {
        let entry = world.repos().read().expect("read").remove(&alpha);
        entry.expect("listed").failure
    };
    let (code, _, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(
        stderr.contains("could not ask the origin of alpha"),
        "{stderr}"
    );
    assert!(failure().is_some());
    std::fs::rename(&gone, world.origin("alpha")).expect("rename");
    world
        .repos()
        .update(|repos| {
            let entry = repos.get_mut(&alpha).expect("listed");
            entry.removed.as_mut().expect("removed").asked = 0;
            entry.failure.as_mut().expect("failed").last = 0;
        })
        .expect("listed");
    let (code, _, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(failure(), None);
}

#[test]
fn a_session_under_a_moved_claude_directory_keeps_its_checkout() {
    let world = World::new("claude-dir");
    let alpha = world.repository("alpha", &[]);
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 24 * 60 * 60);
    for name in ["logs/HEAD", "HEAD"] {
        let file = std::fs::File::options()
            .append(true)
            .open(alpha.join(".git").join(name))
            .expect("open");
        file.set_modified(old).expect("age");
    }
    let slug: String = alpha
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let moved = world.base.join("claude-moved");
    let project = moved.join("projects").join(slug);
    std::fs::create_dir_all(&project).expect("dir");
    std::fs::write(project.join("s.jsonl"), "{}").expect("write");
    let dry_run = |claude: Option<&Path>| {
        let mut command = world.command(&["reclaim", "--dry-run"]);
        command
            .env("HOME", &world.base)
            .env("GREENLIFT_DISK_FLOOR_GIB", "1000000");
        if let Some(dir) = claude {
            command.env("CLAUDE_CONFIG_DIR", dir);
        }
        let (_, stdout, stderr) = said(command.output().expect("greenlift runs"));
        format!("{stdout}{stderr}")
    };
    let used = "alpha kept (used 0 h ago)";
    let with = dry_run(Some(&moved));
    assert!(with.contains(used), "{with}");
    let without = dry_run(None);
    assert!(!without.contains(used), "{without}");
}

/// A `git` that runs the real one, except for the calls whose arguments
/// contain `GONE_ON` made from the directory `GONE_WT`: `GONE_HOW` removes
/// that directory `before` or `after` the call, removes only its programme
/// (`files`) after it, or makes the call `fail`.
const GIT_WRAPPER: &str = r#"#!/bin/sh
case " $* " in *"$GONE_ON"*) hit=$GONE_HOW ;; *) hit= ;; esac
[ "$(pwd -P)" = "$GONE_WT" ] || hit=
case "$hit" in
  fail) echo "fatal: broken on purpose" >&2; exit 128 ;;
  before) rm -rf "$GONE_WT"; exec "$REAL_GIT" "$@" ;;
  after) "$REAL_GIT" "$@"; rc=$?; rm -rf "$GONE_WT"; exit $rc ;;
  files) "$REAL_GIT" "$@"; rc=$?; rm -rf "$GONE_WT/docs/programmes/p"; exit $rc ;;
  *) exec "$REAL_GIT" "$@" ;;
esac
"#;
/// The call of `choose` that dates a checkout's local work.
const DATES_LOCAL_WORK: &str = " log -1 --format=%ct ";
/// The first call that reads a checkout; in the main one, its failure fails
/// the listing of the whole repository.
const READS_THE_CHECKOUT: &str = " status --porcelain ";
/// The call that ends the load of a worktree's copy of a map.
const ENDS_THE_LOAD: &str = " --git-common-dir ";

impl World {
    /// `alpha`, whose map `p` has newer work committed in a linked worktree,
    /// so the listing reads the worktree's copy.
    fn with_ticket_worktree(&self) -> PathBuf {
        let closed = ticket("").replace("\"open\"", "\"closed\"");
        let files = [("map", APPROVED), ("t1", &ticket("")), ("t2", &closed)];
        let alpha = self.repository("alpha", &files);
        let worktree = self.root.join("alpha-wt");
        git(
            &alpha,
            &["worktree", "add", "-q", "-b", "work", "../alpha-wt"],
        );
        let note = format!("{}\nMore.\n", ticket(""));
        std::fs::write(worktree.join("docs/programmes/p/t1.md"), note).expect("write");
        git(&worktree, &["commit", "-q", "-am", "local work"]);
        worktree
    }

    /// Runs greenlift with [`GIT_WRAPPER`] acting in `worktree`.
    fn run_with_git(
        &self,
        args: &[&str],
        worktree: &Path,
        how: &str,
        on: &str,
    ) -> (i32, String, String) {
        let path = std::env::var_os("PATH").expect("PATH");
        let real = std::env::split_paths(&path)
            .map(|dir| dir.join("git"))
            .find(|git| git.is_file())
            .expect("git on PATH");
        let wrapper = self.base.join("bin/git");
        std::fs::write(&wrapper, GIT_WRAPPER).expect("wrapper");
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).expect("mode");
        let mut command = self.command(args);
        command
            .env("REAL_GIT", real)
            .env("GONE_WT", worktree)
            .env("GONE_HOW", how)
            .env("GONE_ON", on);
        said(command.output().expect("greenlift runs"))
    }
}

/// Drives every map while the worktree is removed at the call `on`.
fn drives_past_a_removal(tag: &str, how: &str, on: &str) {
    let world = World::new(tag);
    let worktree = world.with_ticket_worktree();
    let (code, stdout, stderr) = world.run_with_git(&["drive", "--all"], &worktree, how, on);
    assert!(
        !worktree.exists(),
        "the wrapper never fired: {stdout}{stderr}"
    );
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("alpha/p: launched t1"), "{stdout}{stderr}");
}

#[test]
fn a_worktree_removed_before_its_local_work_is_dated_is_skipped() {
    drives_past_a_removal("wt-choose", "before", DATES_LOCAL_WORK);
}

#[test]
fn a_worktree_removed_before_its_map_is_loaded_leaves_the_main_checkouts() {
    drives_past_a_removal("wt-load", "after", DATES_LOCAL_WORK);
}

#[test]
fn a_worktree_removed_between_the_listing_and_its_pass_costs_nothing() {
    drives_past_a_removal("wt-pass", "after", ENDS_THE_LOAD);
}

#[test]
fn a_worktree_whose_files_went_before_its_git_file_leaves_the_main_checkouts() {
    let world = World::new("wt-half");
    let worktree = world.with_ticket_worktree();
    let (code, stdout, stderr) =
        world.run_with_git(&["drive", "--all"], &worktree, "files", DATES_LOCAL_WORK);
    assert!(
        worktree.join(".git").exists() && !worktree.join("docs/programmes/p").exists(),
        "the wrapper never fired: {stdout}{stderr}"
    );
    assert!(
        stderr.contains("reading what the main checkout resolves"),
        "{stderr}"
    );
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("alpha/p: launched t1"), "{stdout}{stderr}");
}

#[test]
fn a_reap_reports_a_worktree_still_on_disk_that_git_cannot_read() {
    let world = World::new("wt-reap-broken");
    let worktree = world.with_ticket_worktree();
    let (code, stdout, stderr) =
        world.run_with_git(&["reap", "--all"], &worktree, "fail", DATES_LOCAL_WORK);
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(stderr.contains("broken on purpose"), "{stderr}");
}

#[test]
fn a_reap_whose_listing_of_one_repository_fails_exits_1() {
    let world = World::new("reap-unlisted");
    let alpha = world.repository("alpha", &[("map", APPROVED), ("t1", &ticket(""))]);
    // Listed after alpha: its success must not clear alpha's failure.
    world.repository("beta", &[("map", APPROVED), ("t1", &ticket(""))]);
    let (code, stdout, stderr) =
        world.run_with_git(&["reap", "--all"], &alpha, "fail", READS_THE_CHECKOUT);
    assert_eq!(code, 1, "{stdout}{stderr}");
    let failed = format!("greenlift: {}: ", alpha.display());
    assert!(
        stderr
            .lines()
            .any(|line| line.starts_with(&failed) && line.contains("broken on purpose")),
        "{stderr}"
    );
}

#[test]
fn a_worktree_still_on_disk_that_git_cannot_read_is_reported() {
    let world = World::new("wt-broken");
    let worktree = world.with_ticket_worktree();
    let (code, stdout, stderr) =
        world.run_with_git(&["drive", "--all"], &worktree, "fail", DATES_LOCAL_WORK);
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(
        stderr.contains("cannot drive ") && stderr.contains("broken on purpose"),
        "{stderr}"
    );
}

#[test]
fn a_copy_still_on_disk_that_does_not_load_is_reported() {
    let world = World::new("wt-unread");
    let worktree = world.with_ticket_worktree();
    let not_text = worktree.join("docs/programmes/p/t2.md");
    std::fs::write(not_text, [0xff, 0xfe]).expect("write");
    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(
        stderr.contains("cannot drive ") && stderr.contains("t2.md"),
        "{stderr}"
    );
}

#[test]
fn a_map_only_origin_holds_is_driven() {
    let world = World::new("origin-only");
    let alpha = world.repository("alpha", &[]);
    std::fs::create_dir_all(alpha.join("docs/programmes")).expect("dir");
    world.push_elsewhere("alpha", &[("map", APPROVED), ("t1", &ticket(""))]);
    let (code, stdout, stderr) = world.run(&["drive", "--all"]);
    assert!(!alpha.join("docs/programmes/p").exists());
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("alpha/p: launched t1"), "{stdout}{stderr}");
}

#[test]
fn a_named_drive_reads_its_relative_default_directory() {
    let world = World::new("relative");
    let alpha = world.repository("alpha", &[("map", APPROVED), ("t1", &ticket(""))]);
    let mut command = world.command(&["drive", "p", "--dry-run"]);
    let (code, stdout, stderr) = said(
        command
            .current_dir(&alpha)
            .output()
            .expect("greenlift runs"),
    );
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("t1"), "{stdout}{stderr}");
}

#[test]
fn a_reap_survives_a_worktree_removed_after_the_listing() {
    let world = World::new("wt-reap");
    let worktree = world.with_ticket_worktree();
    let (code, stdout, stderr) =
        world.run_with_git(&["reap", "--all"], &worktree, "after", DATES_LOCAL_WORK);
    assert!(
        !worktree.exists(),
        "the wrapper never fired: {stdout}{stderr}"
    );
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(!stderr.contains("greenlift: reap"), "{stderr}");
}

#[test]
fn a_reap_reads_a_map_only_a_linked_worktree_holds() {
    let world = World::new("wt-only");
    let alpha = world.repository("alpha", &[]);
    std::fs::create_dir_all(alpha.join("docs/programmes")).expect("dir");
    let worktree = world.root.join("alpha-wt");
    git(
        &alpha,
        &["worktree", "add", "-q", "-b", "work", "../alpha-wt"],
    );
    let dir = worktree.join("docs/programmes/p");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("map.md"), APPROVED).expect("write");
    std::fs::write(dir.join("t1.md"), ticket("")).expect("write");
    let (code, stdout, stderr) = world.run(&["reap", "--all"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(!stderr.contains("greenlift: reap"), "{stderr}");
}

const DRIVER: &str = "0a000000-0000-4000-8000-000000000001";
const WAITING: &str =
    "greenlift: alpha is in use by a removal or another start; waiting up to 60 s";

/// `alpha` with the open ticket `t1`, on a map a hand launch may start.
fn hand_world(tag: &str) -> (World, PathBuf) {
    let world = World::new(tag);
    let map = "# Demo\n\n## Destination\n\nShip it.\n";
    let alpha = world.repository("alpha", &[("map", map), ("t1", &ticket(""))]);
    (world, alpha)
}

fn paused_map() -> String {
    APPROVED.replace(
        "\n+++\n# Demo",
        "\npause = { reason = \"later\", until = \"2999-01-01\" }\n+++\n# Demo",
    )
}

fn claimed(world: &World, dir: &str) {
    let (code, _, stderr) = world.run(&["claim", "p", "t1", "--dir", dir, "--session", DRIVER]);
    assert_eq!(code, 0, "{stderr}");
}

/// What the test does with the lock once the command waits for it.
enum Lock {
    LetGo,
    Kept,
}

/// Runs `args` while the test holds `alpha`'s lock, calls `meanwhile` once
/// the command says it waits, then does with the lock as told. The exit
/// code, stdout and the whole of stderr. Both signals are at their default
/// there: a background run inherits SIGINT ignored.
fn during_the_wait(
    world: &World,
    alpha: &Path,
    args: &[&str],
    lock: Lock,
    meanwhile: impl FnOnce(u32),
) -> (i32, String, String) {
    use std::io::{BufRead, BufReader, Read};
    use std::os::unix::process::CommandExt;
    let held = world.repos().hold(alpha).expect("lock").expect("free");
    let mut command = world.command(args);
    command
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    // SAFETY: `signal` is async-signal-safe, and nothing else runs between the
    // fork and the exec.
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            Ok(())
        });
    }
    let mut child = command.spawn().expect("greenlift runs");
    let mut stderr = BufReader::new(child.stderr.take().expect("stderr"));
    let mut heard = String::new();
    while !heard.contains(WAITING) {
        let read = stderr.read_line(&mut heard).expect("stderr");
        assert!(read > 0, "ended without waiting: {heard}");
    }
    meanwhile(child.id());
    let held = match lock {
        Lock::LetGo => {
            drop(held);
            None
        }
        Lock::Kept => Some(held),
    };
    stderr.read_to_string(&mut heard).expect("stderr");
    let out = child.wait_with_output().expect("ends");
    drop(held);
    assert_eq!(heard.matches(WAITING).count(), 1, "{heard}");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    (out.status.code().unwrap_or(-1), stdout, heard)
}

fn assert_no_session(world: &World, stderr: &str) {
    assert!(!stderr.contains("greenlift: launching"), "{stderr}");
    let records =
        std::fs::read_dir(world.base.join("state/launches")).map_or(0, |entries| entries.count());
    assert_eq!(records, 0, "{stderr}");
}

#[test]
fn a_hand_launch_waits_for_a_held_repository_and_then_starts() {
    let (world, alpha) = hand_world("wait");
    let dir = alpha.join("docs/programmes/p");
    let dir = dir.to_string_lossy();
    claimed(&world, &dir);
    let launch = ["launch", "p", "t1", "--dir", &dir, "--driver", DRIVER];
    let (code, stdout, stderr) = during_the_wait(&world, &alpha, &launch, Lock::LetGo, |_| {});
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("DONE 1"), "{stdout}{stderr}");
}

/// A cluster launch reads the same checkout: it waits, then starts its actor,
/// or nothing when the map was paused meanwhile.
#[test]
fn a_cluster_launch_waits_for_a_held_repository_too() {
    for paused in [false, true] {
        let (world, alpha) = hand_world(&format!("wait-cluster-{paused}"));
        let launcher = world.base.join("bin/claude");
        std::fs::write(
            world.base.join("config/machine.toml"),
            format!(
                "schema_version = 1\n\n[resources]\ncluster_seats = 1\n\n[drive.cluster.alpha]\nlauncher = \"{}\"\nfork = \"bot/alpha\"\n",
                launcher.display()
            ),
        )
        .expect("machine.toml");
        let actors = world.base.join("bin/kubectl-ate");
        std::fs::write(&actors, "#!/bin/sh\necho 'NAME STATE'\n").expect("actors");
        std::fs::set_permissions(&actors, std::fs::Permissions::from_mode(0o755)).expect("mode");
        let dir = alpha.join("docs/programmes/p");
        let dir = dir.to_string_lossy();
        claimed(&world, &dir);
        let launch = [
            "launch",
            "p",
            "t1",
            "--dir",
            &dir,
            "--driver",
            DRIVER,
            "--cluster",
        ];
        let (code, stdout, stderr) = during_the_wait(&world, &alpha, &launch, Lock::LetGo, |_| {
            if paused {
                commit_and_push(&alpha, &[("map", &paused_map())]);
            }
        });
        if paused {
            assert_eq!(code, 8, "{stdout}{stderr}");
            assert_no_session(&world, &stderr);
        } else {
            assert_eq!(code, 0, "{stdout}{stderr}");
            assert!(stdout.contains("DONE 1"), "{stdout}{stderr}");
            let record = std::fs::read_dir(world.base.join("state/launches"))
                .expect("launches")
                .map(|entry| entry.expect("entry").path())
                .find(|path| path.to_string_lossy().ends_with(".launch.json"))
                .expect("a launch record");
            let record = std::fs::read_to_string(record).expect("record");
            let record: serde_json::Value = serde_json::from_str(&record).expect("json");
            assert_eq!(record["cluster"], true, "{record}");
        }
    }
}

#[test]
fn a_signal_ends_the_wait_for_a_repository_with_nothing_claimed() {
    for (signal, expected) in [("INT", 130), ("TERM", 143)] {
        let (world, alpha) = hand_world(&format!("wait-{signal}"));
        let dir = alpha.join("docs/programmes/p");
        let dir = dir.to_string_lossy();
        claimed(&world, &dir);
        let launch = ["launch", "p", "t1", "--dir", &dir, "--driver", DRIVER];
        // The lock is kept: only the signal can end the wait this soon.
        let began = std::time::Instant::now();
        let (code, stdout, stderr) = during_the_wait(&world, &alpha, &launch, Lock::Kept, |pid| {
            let sent = Command::new("kill")
                .args([&format!("-{signal}"), &pid.to_string()])
                .status()
                .expect("kill runs");
            assert!(sent.success());
        });
        assert!(began.elapsed().as_secs() < 30, "{stderr}");
        assert_eq!(code, expected, "{stdout}{stderr}");
        assert!(
            stderr.contains("t1 not launched: interrupted; no session was started"),
            "{stderr}"
        );
        assert!(
            stderr.contains("next: greenlift programme launch p t1")
                && stderr.contains("or give the ticket back: greenlift programme release p t1"),
            "{stderr}"
        );
        assert_no_session(&world, &stderr);
    }
}

fn set_kill_switch(world: &World) {
    let out = world
        .greenlift()
        .args(["orchestrator", "stop", "--reason", "test"])
        .output()
        .expect("greenlift runs");
    let (code, _, stderr) = said(out);
    assert_eq!(code, 0, "{stderr}");
}

#[test]
fn a_kill_switch_set_during_the_wait_starts_nothing() {
    let (world, alpha) = hand_world("wait-stop");
    let dir = alpha.join("docs/programmes/p");
    let dir = dir.to_string_lossy();
    claimed(&world, &dir);
    let launch = ["launch", "p", "t1", "--dir", &dir, "--driver", DRIVER];
    let (code, stdout, stderr) = during_the_wait(&world, &alpha, &launch, Lock::LetGo, |_| {
        set_kill_switch(&world)
    });
    assert_eq!(code, 3, "{stdout}{stderr}");
    assert!(stderr.contains("orchestrator stopped"), "{stderr}");
    assert_no_session(&world, &stderr);
}

/// `relaunch` took the host's place itself, so only the launch's own read of
/// the switch can see it.
#[test]
fn a_kill_switch_set_during_a_relaunchs_wait_starts_nothing() {
    let (world, alpha) = hand_world("wait-relaunch");
    let dir = alpha.join("docs/programmes/p");
    let dir = dir.to_string_lossy();
    let relaunch = ["relaunch", "p", "t1", "--dir", &dir, "--session", DRIVER];
    let (code, stdout, stderr) = during_the_wait(&world, &alpha, &relaunch, Lock::LetGo, |_| {
        set_kill_switch(&world)
    });
    assert_eq!(code, 3, "{stdout}{stderr}");
    assert!(stdout.contains("launch_failed"), "{stdout}{stderr}");
    assert!(stderr.contains("orchestrator stopped"), "{stderr}");
    assert_no_session(&world, &stderr);
}

/// The claim `relaunch` took goes back, so a `launch` retry would be refused.
#[test]
fn a_relaunch_whose_launch_fails_names_itself_as_the_retry() {
    let (world, alpha) = hand_world("wait-retry");
    let dir = alpha.join("docs/programmes/p");
    let dir = dir.to_string_lossy();
    let relaunch = ["relaunch", "p", "t1", "--dir", &dir, "--session", DRIVER];
    let mut claims = None;
    let (code, stdout, stderr) = during_the_wait(&world, &alpha, &relaunch, Lock::LetGo, |_| {
        let programmes = std::fs::read_dir(world.base.join("state/claims"))
            .expect("claims")
            .map(|entry| entry.expect("entry").path().join("p/.lock"));
        let lock = programmes
            .into_iter()
            .find(|lock| lock.exists())
            .expect("a claim lock");
        claims = LockFile::try_acquire_private(&lock).expect("lock");
        assert!(claims.is_some(), "the claim lock is free");
    });
    drop(claims);
    assert_ne!(code, 0, "{stdout}{stderr}");
    let next: Vec<&str> = stderr
        .lines()
        .filter(|line| line.starts_with("next: "))
        .collect();
    let retry = format!("next: greenlift programme relaunch p t1 --dir {dir} --session {DRIVER}");
    assert_eq!(next, [retry.as_str()], "{stderr}");
    assert_no_session(&world, &stderr);
}

#[test]
fn a_pause_set_during_the_wait_starts_nothing() {
    let (world, alpha) = hand_world("wait-pause");
    let dir = alpha.join("docs/programmes/p");
    let dir = dir.to_string_lossy();
    claimed(&world, &dir);
    let launch = ["launch", "p", "t1", "--dir", &dir, "--driver", DRIVER];
    let (code, stdout, stderr) = during_the_wait(&world, &alpha, &launch, Lock::LetGo, |_| {
        commit_and_push(&alpha, &[("map", &paused_map())]);
    });
    assert_eq!(code, 8, "{stdout}{stderr}");
    assert!(stderr.contains("p is paused: "), "{stderr}");
    assert!(stderr.contains("released the claim of"), "{stderr}");
    assert_no_session(&world, &stderr);
}

/// Approved, the map is the tick's.
#[test]
fn an_approval_during_the_wait_starts_nothing() {
    let (world, alpha) = hand_world("wait-approve");
    let dir = alpha.join("docs/programmes/p");
    let dir = dir.to_string_lossy();
    claimed(&world, &dir);
    let launch = ["launch", "p", "t1", "--dir", &dir, "--driver", DRIVER];
    let (code, stdout, stderr) = during_the_wait(&world, &alpha, &launch, Lock::LetGo, |_| {
        commit_and_push(&alpha, &[("map", APPROVED)]);
    });
    assert_eq!(code, 8, "{stdout}{stderr}");
    assert!(stderr.contains("p is driven by the tick"), "{stderr}");
    // The tick can take the ticket.
    let released = format!("released the claim of {DRIVER}");
    assert!(stderr.contains(&released), "{stderr}");
    assert_no_session(&world, &stderr);
}

#[test]
fn a_ticket_closed_during_the_wait_starts_nothing() {
    let (world, alpha) = hand_world("wait-close");
    let dir = alpha.join("docs/programmes/p");
    let dir = dir.to_string_lossy();
    claimed(&world, &dir);
    let launch = ["launch", "p", "t1", "--dir", &dir, "--driver", DRIVER];
    let closed = ticket("").replace("\"open\"", "\"closed\"") + "\n## Resolution\n\nDone.\n";
    let (code, stdout, stderr) = during_the_wait(&world, &alpha, &launch, Lock::LetGo, |_| {
        commit_and_push(&alpha, &[("t1", &closed)]);
    });
    assert_eq!(code, 2, "{stdout}{stderr}");
    assert!(stderr.contains("t1: no open ticket"), "{stderr}");
    assert_no_session(&world, &stderr);
}

/// Puts `script`, a `git` that sticks on arguments matching `stuck`, on
/// `command`'s `PATH`, and sends the command's stdout to a file.
fn stick_git(world: &World, command: &mut Command, script: &str, stuck: &str) {
    let real = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .expect("git on PATH");
    shell_script(&world.base.join("bin/git"), script);
    command
        .env("HOME", &world.base)
        .env("REAL_GIT", real)
        .env("FAKE_DIR", &world.base)
        .env("FAKE_STUCK", stuck)
        .stdout(std::fs::File::create(world.base.join("stdout")).expect("output"));
}

/// The second Ctrl-C comes inside the 500 ms the launches probe's `git` has
/// between its SIGTERM and its SIGKILL.
#[test]
fn a_second_ctrl_c_during_reap_s_launches_probe_leaves_no_git() {
    let world = World::new("tty-launches");
    let closed = ticket("").replace("\"open\"", "\"closed\"") + "\n## Resolution\n\nDone.\n";
    let alpha = world.repository("alpha", &[("map", APPROVED), ("t1", &closed)]);
    let mut command = world.command(&["reap", "p"]);
    command.current_dir(&alpha);
    // Only a `git` of the probe sticks, never one of the reap that runs it.
    // Its stderr is a pipe the killed probe leaves with no reader, and the
    // shell reports there the `sleep` a SIGTERM ended: SIGPIPE would end it.
    let script = format!(
        "case \"$(ps -o command= -p $PPID)\" in\n  *\"programme launches\"*) exec 2>/dev/null ;;\n  *) exec \"$REAL_GIT\" \"$@\" ;;\nesac\n{}",
        pty::STUCK_GIT
    );
    stick_git(&world, &mut command, &script, "*");
    let (status, _, seen) = pty::second_ctrl_c(command, &world.base, |terminal, out| {
        terminal.wait_for(
            "SIGTERM of the git",
            std::time::Duration::from_secs(10),
            |_| out.join("asked").exists(),
        );
        let pid = std::fs::read_to_string(out.join("hung")).expect("pid");
        let pid = pid.trim().parse().expect("pid");
        assert!(pty::alive(pid), "the grace ended before the second Ctrl-C");
    });
    assert_eq!(status.code(), Some(130), "{status:?}: {seen:?}");
    assert!(
        seen.contains("this report is partial, run the same command again"),
        "{seen:?}"
    );
}

/// Types two Ctrl-C, 2 ms apart, at `command` while its `git` whose arguments
/// match `stuck` hangs. 2 ms is under the wait's 20 ms pace, so most runs type
/// the second one before the wait has killed that `git`. A run that misses
/// that window may end by the signal, with no exit code.
fn a_second_ctrl_c_leaves_no_git(world: &World, mut command: Command, stuck: &str) {
    stick_git(world, &mut command, pty::STUCK_GIT, stuck);
    let (status, _, seen) = pty::second_ctrl_c(command, &world.base, |_, _| {
        std::thread::sleep(std::time::Duration::from_millis(2));
    });
    use std::os::unix::process::ExitStatusExt;
    assert!(
        matches!(
            (status.code(), status.signal()),
            (Some(130), _) | (None, Some(libc::SIGINT))
        ),
        "{status:?}: {seen:?}"
    );
}

/// Stands in, on `PATH`, for what `reclaim --yes` would do to the machine
/// running the test: each tool cleaner does nothing, and `find` answers for
/// every entry of `/private/tmp` that it holds a `.git`, so none is removed.
fn keep_off_the_machine(world: &World) {
    let bin = world.base.join("bin");
    for tool in ["brew", "cargo", "npm", "go", "uv", "pnpm"] {
        shell_script(&bin.join(tool), "exit 0\n");
    }
    shell_script(&bin.join("find"), "echo \"$1\"\n");
    std::fs::create_dir_all(world.base.join("tmp")).expect("dir");
}

/// A prune deletes store files that an offline install needs, so not even a
/// reclaim that cannot reach its floor runs `pnpm`.
#[test]
fn a_reclaim_short_of_its_floor_never_runs_pnpm() {
    let world = World::new("keep-pnpm");
    keep_off_the_machine(&world);
    let bin = world.base.join("bin");
    let calls = |tool: &str| world.base.join(format!("{tool}.calls"));
    for tool in ["npm", "pnpm"] {
        let record = format!("echo \"$*\" >> '{}'\n", calls(tool).display());
        shell_script(&bin.join(tool), &record);
    }
    // No tool is running, whatever this machine is doing.
    shell_script(&bin.join("pgrep"), "exit 1\n");
    let mut command = world.command(&["reclaim", "--yes"]);
    command
        .env("HOME", &world.base)
        .env("TMPDIR", world.base.join("tmp"))
        .env("GREENLIFT_DISK_FLOOR_GIB", "1000000");
    let (code, stdout, stderr) = said(command.output().expect("greenlift runs"));
    assert_eq!(code, 1, "{stdout}{stderr}");
    let npm = std::fs::read_to_string(calls("npm")).unwrap_or_default();
    assert_eq!(npm, "cache clean --force\n", "{stdout}{stderr}");
    assert!(!calls("pnpm").exists(), "{stdout}{stderr}");
    let said = format!("{stdout}{stderr}");
    assert!(!said.contains("pnpm store prune"), "{said}");
}

/// `reclaim --yes` of `alpha`, idle long enough for `reclaim` to check whether
/// it can go, stuck in its `git` whose arguments match `stuck`.
fn a_second_ctrl_c_during_reclaim_leaves_no_git(tag: &str, stuck: &str) {
    let world = World::new(tag);
    let alpha = world.repository("alpha", &[]);
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 24 * 60 * 60);
    for name in ["logs/HEAD", "HEAD"] {
        let file = std::fs::File::options()
            .append(true)
            .open(alpha.join(".git").join(name))
            .expect("open");
        file.set_modified(old).expect("age");
    }
    keep_off_the_machine(&world);
    let mut command = world.command(&["reclaim", "--yes"]);
    command
        .env("GREENLIFT_DISK_FLOOR_GIB", "1000000")
        .env("TMPDIR", world.base.join("tmp"));
    a_second_ctrl_c_leaves_no_git(&world, command, stuck);
}

/// A probe of `reclaim`, run by its probe runner.
#[test]
fn a_second_ctrl_c_during_a_reclaim_probe_leaves_no_git() {
    a_second_ctrl_c_during_reclaim_leaves_no_git("tty-probe", "*status --porcelain*");
}

/// A `git` of `reclaim` that reads its stdin.
#[test]
fn a_second_ctrl_c_during_reclaim_s_fed_git_leaves_no_git() {
    a_second_ctrl_c_during_reclaim_leaves_no_git("tty-fed", "*rev-list --stdin*");
}

#[test]
fn a_second_ctrl_c_during_a_clone_leaves_no_git() {
    let world = World::new("tty-clone");
    world.repository("alpha", &[]);
    world.remove("alpha", &[]);
    let command = world.command(&["repos", "clone", "alpha"]);
    a_second_ctrl_c_leaves_no_git(&world, command, "*clone -q -- *");
}
