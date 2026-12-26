//! `greenlift programme file-inbox` against a local bare-repo origin, with a
//! fake `gh` on `PATH`: lines become committed tickets on one pushed branch,
//! one pull request is asked for, and a second run files nothing.

use crate::common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use greenlift_core::git::git_command;
use greenlift_core::procs::LockFile;
use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\n+++\n# Follow-ups\n";

const TWO: &str =
    "2026-01-05 aaaaaaaa Fix the bump queue. It stalls\n- 2026-01-05 bbbbbbbb Drain the inbox\n";

/// Logs each call; `pr create` fails while `gh-fails` exists.
const GH: &str = r#"#!/bin/sh
root="$(dirname "$0")/.."
echo "$1 $2" >> "$root/gh.log"
if [ -e "$root/gh-unserved" ]; then
  echo 'none of the git remotes point to a known GitHub host' >&2; exit 1
fi
case "$2" in
  list) echo '[]' ;;
  create)
    if [ -e "$root/gh-hangs" ]; then touch "$root/gh-started"; sleep 300; fi
    if [ -e "$root/gh-fails" ]; then echo 'gh: server error' >&2; exit 1; fi
    echo 'https://forge.example/pr/1' ;;
esac
"#;

struct World {
    _scratch: TempDir,
    root: PathBuf,
}

impl World {
    fn new(tag: &str, inbox: &str) -> Self {
        let scratch = short_temp_dir(&format!("inbox-{tag}"));
        let root = scratch.to_path_buf();
        let world = Self {
            _scratch: scratch,
            root,
        };
        std::fs::write(
            world.root.join("gitconfig"),
            "[user]\nname = test\nemail = test@example.com\n[core]\nhooksPath = /dev/null\n\
             [init]\ntemplateDir =\n[commit]\ngpgsign = false\n",
        )
        .expect("gitconfig");
        let shims = world.root.join("bin");
        std::fs::create_dir_all(&shims).expect("shim dir");
        std::fs::write(shims.join("gh"), GH).expect("gh");
        std::fs::set_permissions(shims.join("gh"), std::fs::Permissions::from_mode(0o755))
            .expect("executable");
        std::fs::create_dir_all(world.origin()).expect("origin dir");
        world.git(&world.origin(), &["init", "-q", "--bare", "-b", "main"]);
        let repo = world.repo();
        std::fs::create_dir_all(repo.join("docs/programmes/follow-ups")).expect("programme");
        world.git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("docs/programmes/follow-ups/map.md"), MAP).expect("map");
        world.git(&repo, &["add", "."]);
        world.git(&repo, &["commit", "-q", "-m", "init"]);
        let origin = world.origin().display().to_string();
        world.git(&repo, &["remote", "add", "origin", &origin]);
        world.git(&repo, &["push", "-q", "origin", "main"]);
        std::fs::create_dir_all(repo.join(".git/greenharness")).expect("inbox dir");
        std::fs::write(world.inbox(), inbox).expect("inbox");
        world
    }

    fn origin(&self) -> PathBuf {
        self.root.join("origin.git")
    }

    fn repo(&self) -> PathBuf {
        self.root.join("alpha")
    }

    fn inbox(&self) -> PathBuf {
        self.repo().join(".git/greenharness/inbox.md")
    }

    fn claimed(&self) -> PathBuf {
        self.repo().join(".git/greenharness/inbox.claimed.md")
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let out = git_command(dir)
            .env("GIT_CONFIG_GLOBAL", self.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn file_inbox(&self, extra: &[&str]) -> Output {
        self.command(extra).output().expect("greenlift runs")
    }

    fn command(&self, extra: &[&str]) -> Command {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let shims = std::iter::once(self.root.join("bin")).chain(std::env::split_paths(&path));
        let mut command = common::greenlift(BIN);
        command
            .env("PATH", std::env::join_paths(shims).expect("PATH"))
            .env("GREENLIFT_STATE_DIR", self.root.join("state"))
            .env("GREENLIFT_SESSION_ID", "aaaaaaaa-test")
            .env("GIT_CONFIG_GLOBAL", self.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["programme", "file-inbox", "--dir"])
            .arg(self.repo())
            .args(extra);
        command
    }

    fn refs(&self, under: &str) -> Vec<String> {
        self.git(
            &self.origin(),
            &["for-each-ref", "--format=%(refname)", under],
        )
        .lines()
        .map(str::to_string)
        .collect()
    }

    fn created_pull_requests(&self) -> usize {
        std::fs::read_to_string(self.root.join("gh.log"))
            .unwrap_or_default()
            .lines()
            .filter(|line| *line == "pr create")
            .count()
    }

    fn pushed_branch(&self) -> String {
        let branches = self.refs("refs/heads/chore/");
        assert_eq!(branches.len(), 1, "{branches:?}");
        branches[0].clone()
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn assert_exit(out: &Output, code: i32) {
    assert_eq!(out.status.code(), Some(code), "{}", text(&out.stderr));
}

#[test]
fn two_lines_become_two_committed_tickets_and_a_second_run_adds_nothing() {
    let world = World::new("two", TWO);
    let first = world.file_inbox(&[]);
    assert_exit(&first, 0);
    let branch = world.pushed_branch();
    let stdout = text(&first.stdout);
    let paths: Vec<&str> = stdout
        .lines()
        .map(|line| line.split_once('\t').expect("pair and path").1)
        .collect();
    assert_eq!(paths.len(), 2, "{stdout}");
    let held = |path: &str| world.git(&world.origin(), &["show", &format!("{branch}:{path}")]);
    assert!(paths[0].ends_with("-fix-the-bump-queue.md"), "{stdout}");
    assert!(held(paths[0]).contains("Fix the bump queue. It stalls"));
    assert!(held(paths[0]).contains("type = \"task\"\nmode = \"afk\""));
    assert!(held(paths[1]).contains("Drain the inbox"));
    assert_eq!(world.created_pull_requests(), 1);
    assert!(text(&first.stderr).contains("pr: https://forge.example/pr/1"));
    assert!(!world.inbox().exists() && !world.claimed().exists());
    assert!(!world.root.join("alpha-wt-file-inbox").exists());
    let reserved = world.refs("refs/programmes/ids/");
    assert_eq!(reserved.len(), 2);

    std::fs::write(world.inbox(), TWO).expect("requeued");
    let second = world.file_inbox(&[]);
    assert_exit(&second, 0);
    assert!(text(&second.stdout).is_empty());
    assert!(text(&second.stderr).contains("filed=0 already=2 kept=0"));
    assert_eq!(world.refs("refs/programmes/ids/"), reserved);
    assert_eq!(world.created_pull_requests(), 1);
}

#[test]
fn a_claimed_file_left_behind_is_resumed_before_the_inbox() {
    let world = World::new("resume", "2026-01-05 aaaaaaaa Later line\n");
    std::fs::write(world.claimed(), "2026-01-05 aaaaaaaa Earlier line\n").expect("claimed");
    let out = world.file_inbox(&[]);
    assert_exit(&out, 25);
    assert!(text(&out.stdout).contains("-earlier-line.md"));
    assert!(text(&out.stderr).contains("1 lines still in inbox.md"));
    assert!(!world.claimed().exists());
    assert_eq!(
        std::fs::read_to_string(world.inbox()).expect("inbox"),
        "2026-01-05 aaaaaaaa Later line\n"
    );
}

#[test]
fn a_held_lock_exits_3_and_leaves_the_inbox() {
    let world = World::new("held", TWO);
    let lock = world.repo().join(".git/greenharness/inbox.lock");
    let _held = LockFile::try_acquire_private(&lock)
        .expect("lock file")
        .expect("free");
    let out = world.file_inbox(&[]);
    assert_exit(&out, 3);
    assert_eq!(std::fs::read_to_string(world.inbox()).expect("inbox"), TWO);
}

#[test]
fn an_unreachable_origin_exits_23_and_leaves_the_inbox() {
    let world = World::new("gone", TWO);
    std::fs::rename(world.origin(), world.root.join("moved.git")).expect("moved");
    let out = world.file_inbox(&[]);
    assert_exit(&out, 23);
    assert_eq!(std::fs::read_to_string(world.inbox()).expect("inbox"), TWO);
    assert!(!world.claimed().exists());
}

#[test]
fn a_failed_pull_request_is_opened_by_the_rerun_with_no_new_commit() {
    let world = World::new("pr", TWO);
    std::fs::write(world.root.join("gh-fails"), "").expect("flag");
    let first = world.file_inbox(&[]);
    assert_exit(&first, 1);
    let branch = world.pushed_branch();
    let head = world.git(&world.origin(), &["rev-parse", &branch]);
    std::fs::remove_file(world.root.join("gh-fails")).expect("cleared");
    let second = world.file_inbox(&[]);
    assert_exit(&second, 0);
    assert!(text(&second.stderr).contains("pr: https://forge.example/pr/1"));
    assert_eq!(world.git(&world.origin(), &["rev-parse", &branch]), head);
}

#[test]
fn a_dry_run_changes_neither_the_inbox_nor_a_ref() {
    let world = World::new("dry", TWO);
    let before = world.git(&world.repo(), &["for-each-ref"]);
    let out = world.file_inbox(&["--dry-run", "--json"]);
    assert_exit(&out, 0);
    let stdout = text(&out.stdout);
    assert_eq!(stdout.matches("\"would_file\"").count(), 2, "{stdout}");
    assert!(stdout.trim_end().ends_with("{\"pr\":null}"), "{stdout}");
    assert_eq!(std::fs::read_to_string(world.inbox()).expect("inbox"), TWO);
    assert_eq!(world.git(&world.repo(), &["for-each-ref"]), before);
    assert!(world.refs("refs/programmes/ids/").is_empty());
}

#[test]
fn a_remote_gh_does_not_serve_gets_the_branch_and_no_pull_request() {
    let world = World::new("unserved", TWO);
    std::fs::write(world.root.join("gh-unserved"), "").expect("flag");
    let out = world.file_inbox(&["--json"]);
    assert_exit(&out, 0);
    let branch = world.pushed_branch();
    let name = branch.trim_start_matches("refs/heads/");
    assert!(
        text(&out.stderr).contains(&format!("open the pull request for branch {name} by hand")),
        "{}",
        text(&out.stderr)
    );
    assert!(text(&out.stdout).trim_end().ends_with("{\"pr\":null}"));
    assert_eq!(world.created_pull_requests(), 0);
}

#[test]
fn a_reservation_marked_file_inbox_is_taken_over_by_the_rerun() {
    let world = World::new("takeover", "2026-01-05 aaaaaaaa Drain the inbox\n");
    let hooks = world.root.join("hooks");
    std::fs::create_dir_all(&hooks).expect("hooks");
    std::fs::write(hooks.join("pre-commit"), "#!/bin/sh\nexit 1\n").expect("hook");
    std::fs::set_permissions(
        hooks.join("pre-commit"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("executable");
    let hooks = hooks.display().to_string();
    world.git(&world.repo(), &["config", "core.hooksPath", &hooks]);
    assert_exit(&world.file_inbox(&[]), 1);
    let reserved = world.refs("refs/programmes/ids/");
    assert_eq!(reserved.len(), 1);

    world.git(&world.repo(), &["config", "--unset", "core.hooksPath"]);
    let out = world.file_inbox(&[]);
    assert_exit(&out, 0);
    assert_eq!(world.refs("refs/programmes/ids/"), reserved);
    let pair = reserved[0].rsplit('/').next().expect("pair");
    assert!(
        text(&out.stdout).starts_with(&format!("{pair}\t")),
        "{}",
        text(&out.stdout)
    );
}

#[test]
fn a_sigint_stops_a_hung_gh_and_the_rerun_opens_the_pull_request() {
    let world = World::new("sigint", TWO);
    let hang = world.root.join("gh-hangs");
    std::fs::write(&hang, "").expect("flag");
    let child = world
        .command(&[])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("greenlift starts");
    let waited = Instant::now();
    while !world.root.join("gh-started").exists() {
        assert!(waited.elapsed() < Duration::from_secs(120), "gh never ran");
        std::thread::sleep(Duration::from_millis(50));
    }
    let signalled = Instant::now();
    let sent = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("kill");
    assert!(sent.success());
    let out = child.wait_with_output().expect("greenlift ends");
    assert_exit(&out, 130);
    // Well under the 120 s `gh` deadline and the 300 s the child sleeps.
    assert!(signalled.elapsed() < Duration::from_secs(60));
    let said = text(&out.stderr);
    assert!(
        said.contains("the filed tickets are not published"),
        "{said}"
    );
    assert!(said.contains("no line is left unfiled"), "{said}");
    assert!(
        said.contains("resume: greenlift programme file-inbox"),
        "{said}"
    );

    std::fs::remove_file(&hang).expect("unhang");
    let reserved = world.refs("refs/programmes/ids/");
    let again = world.file_inbox(&[]);
    assert_exit(&again, 0);
    assert!(text(&again.stderr).contains("pr: https://forge.example/pr/1"));
    assert_eq!(world.refs("refs/programmes/ids/"), reserved);
}
