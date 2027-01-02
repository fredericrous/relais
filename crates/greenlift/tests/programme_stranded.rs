//! `greenlift programme stranded`, end to end: the real binary on a git origin
//! with worktrees, and stub `gh`, `greengate`, `greenbelay` and `lsof` that
//! record their arguments. Origins are reached through a stub ssh, so the
//! remote reads as GitHub's.

// The stubs are shell scripts.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use greenlift_core::procs::LockFile;
use greenlift_core::test_support::{temp_dir, TempDir};
use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");
const MAP: &str = "+++\nstatus = \"approved\"\napproved = \"2026-01-01\"\n+++\n\n# P\n\n\
## Destination\n\nDone.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\n## Not yet specified\n\n## Out of scope\n";

struct World {
    root: TempDir,
}

impl World {
    fn new() -> Self {
        let world = Self {
            root: temp_dir("stranded-cli"),
        };
        for dir in ["bin", "home", "repos", "origins", "boards", "pulls", "wt"] {
            std::fs::create_dir_all(world.path(dir)).expect("dir");
        }
        let log = world.path("calls.log").display().to_string();
        let record = format!("#!/bin/sh\necho \"${{0##*/}} $*\" >> '{log}'\n");
        let data = world.root.display().to_string();
        world.script(
            "ssh-stub",
            &format!(
                "#!/bin/sh\nfor last; do :; done\nrepo=${{last##*/}}\nrepo=${{repo%\\'}}\n\
                 exec ${{last%% *}} '{data}/origins/'\"$repo\"\n"
            ),
        );
        world.script(
            "greenbelay",
            &format!(
                "{record}case $1 in\n\
                 board) echo \"board-env $(pwd -P)|$GREENBELAY_PLAN_ROOT\" >> '{log}'\n\
                 cat '{data}/boards/'\"${{PWD##*/}}\" ;;\n\
                 tree-sha) printf '%064d\\n' 0 ;;\nesac\n"
            ),
        );
        world.script(
            "gh",
            &format!(
                "{record}echo \"gh-env ${{GREENBELAY_PLAN_ROOT-unset}}\" >> '{log}'\n\
                 [ \"$1 $2\" = 'pr list' ] && cat '{data}/pulls/'\"${{4##*/}}\"\n"
            ),
        );
        world.script(
            "greengate",
            &format!("{record}case $1 in\nci|ship) exit 0 ;;\n*) exit 1 ;;\nesac\n"),
        );
        world.script("lsof", &format!("{record}exit 1\n"));
        world
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn script(&self, name: &str, text: &str) {
        let path = self.path("bin").join(name);
        std::fs::write(&path, text).expect("script");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
    }

    fn command(&self, program: &str) -> Command {
        let path = std::env::var("PATH").unwrap_or_default();
        let mut command = Command::new(program);
        command
            .env_remove("GREENBELAY_PLAN_ROOT")
            .env("PATH", format!("{}:{path}", self.path("bin").display()))
            .env("HOME", self.path("home"))
            .env("GREENLIFT_STATE_DIR", self.path("state"))
            .env("GREENLIFT_PROGRAMME_ROOT", self.path("repos"))
            .env("GREENLIFT_DISK_FLOOR_GIB", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        command
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let out = self
            .command("git")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn commit(&self, dir: &Path, file: &str, text: &str) -> String {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(path, text).expect("write");
        self.git(dir, &["add", file]);
        self.git(dir, &["commit", "-qm", file]);
        self.git(dir, &["rev-parse", "HEAD"])
    }

    /// A clone holding an approved map, its origin named as GitHub's.
    fn repository(&self, name: &str) -> PathBuf {
        let origin = self.path("origins").join(format!("{name}.git"));
        let clone = self.path("repos").join(name);
        let (origin, at) = (origin.display().to_string(), clone.display().to_string());
        self.git(&self.root, &["init", "-q", "--bare", "-b", "main", &origin]);
        self.git(&self.root, &["clone", "-q", &origin, &at]);
        let url = format!("git@github.com:acme/{name}.git");
        let ssh = self.path("bin/ssh-stub").display().to_string();
        for (key, value) in [
            ("user.name", "t"),
            ("user.email", "t@t"),
            ("commit.gpgsign", "false"),
            ("ssh.variant", "simple"),
            ("core.sshCommand", ssh.as_str()),
            ("remote.origin.url", url.as_str()),
        ] {
            self.git(&clone, &["config", key, value]);
        }
        self.git(&clone, &["checkout", "-qB", "main"]);
        self.commit(&clone, "docs/programmes/p/map.md", MAP);
        self.git(&clone, &["push", "-qu", "origin", "main"]);
        self.git(&clone, &["remote", "set-head", "origin", "main"]);
        self.pulls(name, &[]);
        clone
    }

    /// A branch of one commit in its own worktree; the worktree and head.
    fn branch(&self, clone: &Path, name: &str) -> (PathBuf, String) {
        let path = self.path("wt").join(name.replace('/', "-"));
        let at = path.display().to_string();
        let args = [
            "worktree",
            "add",
            "-q",
            "--no-track",
            "-b",
            name,
            &at,
            "origin/main",
        ];
        self.git(clone, &args);
        let file = format!("{}.txt", name.replace('/', "-"));
        let head = self.commit(&path, &file, name);
        (path, head)
    }

    fn pushed(&self, clone: &Path, name: &str) -> (PathBuf, String) {
        let made = self.branch(clone, name);
        self.git(&made.0, &["push", "-q", "origin", name]);
        made
    }

    /// The board of `repo`: each of `branches` with a gone owner.
    fn board(&self, repo: &str, branches: &[&str]) {
        let entries: Vec<Value> = branches
            .iter()
            .map(|branch| {
                json!({"path": null, "branch": branch, "sessions": [],
                    "owner": {"state": "gone"}, "pushed": null})
            })
            .collect();
        let board = json!([{"path": self.path("repos").join(repo), "worktrees": entries}]);
        std::fs::write(self.path("boards").join(repo), board.to_string()).expect("board");
    }

    fn pulls(&self, repo: &str, open: &[(u64, &str, &str)]) {
        let listed: Vec<Value> = open
            .iter()
            .map(|(number, branch, head)| {
                json!({"number": number, "state": "OPEN", "headRefName": branch,
                    "headRefOid": head, "isDraft": false, "mergeable": "MERGEABLE",
                    "url": format!("https://github.com/acme/{repo}/pull/{number}"),
                    "body": "", "isCrossRepository": false, "baseRefName": "main"})
            })
            .collect();
        std::fs::write(
            self.path("pulls").join(repo),
            Value::from(listed).to_string(),
        )
        .expect("pulls");
    }

    /// `widget` with a green reviewed PR and a dirty worktree.
    fn widget(&self) -> PathBuf {
        let clone = self.repository("widget");
        let (_, head) = self.pushed(&clone, "chore/green");
        let (dirty, _) = self.pushed(&clone, "chore/dirty");
        std::fs::write(dirty.join("new.txt"), "n").expect("write");
        self.pulls("widget", &[(7, "chore/green", &head)]);
        self.board("widget", &["chore/green", "chore/dirty"]);
        let reviews = self.path("home/.claude/greenbelay/implementation-review/by-tree/widget");
        std::fs::create_dir_all(&reviews).expect("reviews");
        let verdict = reviews.join(format!("{}.json", "0".repeat(64)));
        std::fs::write(verdict, r#"{"verdict":"approve"}"#).expect("verdict");
        clone
    }

    fn stranded(&self, args: &[&str]) -> Output {
        self.command(BIN)
            .args(["programme", "stranded"])
            .args(args)
            .current_dir(&*self.root)
            .output()
            .expect("greenlift runs")
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap_or_default()
    }

    fn events(&self, kind: &str) -> Vec<Value> {
        self.read("state/orchestrator/events.jsonl")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("event"))
            .filter(|event| event["kind"] == kind)
            .collect()
    }

    fn assert_nothing_mutated(&self) {
        let calls = self.read("calls.log");
        for mutating in [
            "greengate land",
            "greengate ship",
            "gh pr create",
            "gh run rerun",
        ] {
            assert!(!calls.contains(mutating), "{mutating}: {calls}");
        }
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_dry_run_lists_the_classes_takes_no_lock_and_mutates_nothing() {
    let world = World::new();
    let clone = world.widget();
    world.branch(&clone, "chore/local");
    world.board("widget", &["chore/green", "chore/dirty", "chore/local"]);
    std::fs::create_dir_all(world.path("state/orchestrator")).expect("state");
    let lock_path = world.path("state/orchestrator/stranded.lock");
    let held = LockFile::try_acquire_private(&lock_path).expect("lock");

    let out = world.stranded(&["--dry-run"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let listed = text(&out.stdout);
    for wanted in [
        "-> would push\n  widget chore/local\n",
        "green, contains the base (1) -> would merge\n  widget #7 chore/green\n",
        "held (1) -> would hold\n  widget chore/dirty\n    uncommitted files\n",
        "Branches older than 14 days are not read.",
    ] {
        assert!(listed.contains(wanted), "{wanted}: {listed}");
    }
    drop(held);
    assert!(!world.path("state/orchestrator/stranded.json").exists());
    assert!(!world.path("state/orchestrator/events.jsonl").exists());
    world.assert_nothing_mutated();
}

#[test]
fn a_live_pass_merges_and_journals_a_hold_once_over_two_passes() {
    let world = World::new();
    world.widget();

    let out = world.stranded(&["--yes"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("widget: reading the board"));
    assert!(text(&out.stderr).contains("widget chore/green: merge"));
    assert!(world.read("calls.log").contains("greengate ship 7"));
    let merged = world.events("stranded_merged");
    assert_eq!(merged.len(), 1, "{merged:?}");
    assert_eq!(merged[0]["branch"], "chore/green");
    assert!(merged[0]["at"].as_str().is_some_and(|at| at.contains('T')));

    let out = world.stranded(&["--quiet", "--yes"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr), "");
    let held = world.events("stranded_held");
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0]["reason"], "uncommitted files");
    assert!(held[0]["path"]
        .as_str()
        .is_some_and(|path| path.ends_with("chore-dirty")));
}

#[test]
fn a_held_lock_exits_1_naming_the_pid() {
    let world = World::new();
    world.widget();
    std::fs::create_dir_all(world.path("state/orchestrator")).expect("state");
    let lock_path = world.path("state/orchestrator/stranded.lock");
    let mut held = LockFile::try_acquire_private(&lock_path)
        .expect("lock")
        .expect("free");
    held.write_pid().expect("pid");

    let out = world.stranded(&["--yes"]);
    assert_eq!(out.status.code(), Some(1));
    let said = text(&out.stderr);
    let pid = format!("(pid {})", std::process::id());
    assert!(
        said.contains(&pid) && said.contains("stranded.log"),
        "{said}"
    );
    world.assert_nothing_mutated();
}

#[test]
fn json_is_whole_and_exits_1_when_one_repository_fails() {
    let world = World::new();
    world.widget();
    let gadget = world.repository("gadget");
    world.pushed(&gadget, "chore/x");
    // No board for `gadget`: the stub fails.

    let out = world.stranded(&["--json", "--dry-run"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    let rows: Value = serde_json::from_slice(&out.stdout).expect("one JSON array");
    let rows = rows.as_array().expect("array");
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|row| row["repo"] == "widget"));
    let said = text(&out.stderr);
    assert!(said.contains("gadget: greenbelay board exit 1"), "{said}");
    let dir = world.path("repos").join("gadget").display().to_string();
    let next = format!(
        "next: (cd {dir} && GREENBELAY_PLAN_ROOT={dir} greenbelay board --since 14d --json)"
    );
    assert!(said.contains(&next), "{said}");

    // The third failed pass in a row is one event, and only the third.
    for _ in 0..4 {
        world.stranded(&["--quiet", "--yes", "--repo", "gadget"]);
    }
    let unread = world.events("stranded_unread");
    assert_eq!(unread.len(), 1, "{unread:?}");
    assert_eq!(unread[0]["repo"], "gadget");
}

#[test]
fn an_unknown_repository_is_a_usage_error() {
    let world = World::new();
    world.widget();
    let out = world.stranded(&["--yes", "--repo", "nothing"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("--repo nothing"));
}

#[test]
fn a_hand_run_that_writes_needs_yes() {
    let world = World::new();
    world.widget();
    let out = world.stranded(&[]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("--yes"));
    assert_eq!(world.read("calls.log"), "");
    world.assert_nothing_mutated();
}

#[test]
fn a_tick_started_pass_takes_no_step_under_the_stop_file() {
    let world = World::new();
    world.widget();
    std::fs::create_dir_all(world.path("state/orchestrator")).expect("state");
    std::fs::write(world.path("state/orchestrator/stop.json"), "stop").expect("stop");

    let out = world.stranded(&["--from-tick", "--quiet"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(world.read("calls.log"), "");
    assert!(world.events("stranded_merged").is_empty());
}

/// `widget` with one pushed, reviewed branch whose `greengate ci wait` exits
/// `code` saying `ci says no`.
fn waiting_on_ci(code: i32) -> World {
    let world = World::new();
    world.widget();
    world.script(
        "greengate",
        &format!("#!/bin/sh\ncase $1 in\nci) echo 'ci says no' >&2; exit {code} ;;\n*) exit 1 ;;\nesac\n"),
    );
    world
}

fn ci_wait_next(world: &World) -> String {
    let dir = world.path("repos/widget");
    format!(
        "next: (cd {} && greengate ci wait --pr 7 --wait 0)",
        dir.display()
    )
}

#[test]
fn a_ci_wait_that_fails_says_why_above_the_branch_s_failure() {
    let world = waiting_on_ci(2);
    let out = world.stranded(&["--quiet", "--json", "--dry-run"]);
    let said = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{said}");
    serde_json::from_slice::<Value>(&out.stdout).expect("JSON");
    let cause = "greenlift: stranded: widget chore/green: greengate ci wait: exit 2: ci says no";
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(
        lines.iter().filter(|line| **line == cause).count(),
        1,
        "{said}"
    );
    let at = lines.iter().position(|line| *line == cause).expect("cause");
    assert!(
        lines[at + 1].starts_with("greenlift: stranded: widget chore/green: "),
        "{said}"
    );
    assert_eq!(lines[at + 2], ci_wait_next(&world), "{said}");
}

#[test]
fn a_ci_wait_still_pending_says_why_at_exit_11_and_nothing_at_75() {
    for (code, times) in [(11, 1), (75, 0)] {
        let world = waiting_on_ci(code);
        let out = world.stranded(&["--quiet", "--json", "--dry-run"]);
        let said = text(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{code}: {said}");
        let rows: Value = serde_json::from_slice(&out.stdout).expect("JSON");
        let green = rows
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["branch"] == "chore/green"))
            .expect("the branch's row");
        // Both exits are checks still pending, as before the causes were kept.
        assert_eq!(green["class"], "waiting", "{code}: {green}");
        assert_eq!(green["reason"], "checks pending", "{code}: {green}");
        assert_eq!(green["outcome"], "nothing", "{code}: {green}");
        let cause = format!("greengate ci wait: exit {code}: ci says no");
        assert_eq!(said.matches(&cause).count(), times, "{code}: {said}");
        assert_eq!(said.matches(&ci_wait_next(&world)).count(), times, "{said}");
    }
}

#[test]
fn the_next_line_of_an_unread_merge_after_runs_the_read_that_failed() {
    let world = World::new();
    world.widget();
    let pulls = world.path("pulls/widget");
    let mut listed: Value = serde_json::from_str(&world.read("pulls/widget")).expect("pulls");
    listed[0]["body"] = "merge-after: other#7".into();
    std::fs::write(&pulls, listed.to_string()).expect("pulls");
    let (log, root) = (world.path("calls.log"), world.root.display().to_string());
    world.script(
        "gh",
        &format!(
            "#!/bin/sh\necho \"${{0##*/}} $*\" >> '{}'\ncase \"$*\" in\n\
             'pr list '*) cat '{root}/pulls/'\"${{4##*/}}\" ;;\n\
             *'--repo acme/other'*) echo 'not found here' >&2; exit 1 ;;\n\
             *) exit 1 ;;\nesac\n",
            log.display()
        ),
    );

    let out = world.stranded(&["--quiet", "--dry-run"]);
    let said = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{said}");
    // The branch's own failure prints a second `next: gh pr view <url>`: take
    // the line under the merge-after cause.
    let cause = "greenlift: stranded: widget chore/green: \
                 merge-after acme/other#7: gh pr view: exit 1: not found here";
    let lines: Vec<&str> = said.lines().collect();
    let at = lines.iter().position(|line| *line == cause).expect("cause");
    let next = lines[at + 1].strip_prefix("next: ").expect("a next line");
    let read = "gh pr view 7 --repo acme/other --json state";
    assert_eq!(next, read, "{said}");
    let calls = || {
        world
            .read("calls.log")
            .lines()
            .filter(|line| *line == read)
            .count()
    };
    assert_eq!(calls(), 1);

    // As the person runs it: a shell, the same PATH, from another directory.
    let run = world
        .command("sh")
        .args(["-c", next])
        .current_dir(world.path("home"))
        .output()
        .expect("sh runs");
    assert_eq!(run.status.code(), Some(1), "{}", text(&run.stderr));
    assert_eq!(text(&run.stderr), "not found here\n");
    assert_eq!(text(&run.stdout), "");
    assert_eq!(calls(), 2);
}

#[test]
fn an_unreadable_claim_store_is_said_once_for_two_ticket_branches() {
    let world = World::new();
    let clone = world.repository("widget");
    world.pushed(&clone, "prog/p/t1");
    world.pushed(&clone, "prog/p/t2");
    world.board("widget", &["prog/p/t1", "prog/p/t2"]);
    std::fs::create_dir_all(world.path("state")).expect("state");
    // A file where the store's directory belongs.
    std::fs::write(world.path("state/claims"), "").expect("claims");

    let out = world.stranded(&["--quiet", "--dry-run"]);
    let said = text(&out.stderr);
    assert_eq!(said.matches("listing the claims").count(), 1, "{said}");
}

/// The board is read in the main checkout, which alone is the plan root, so
/// `greenbelay` scans no sibling; no other child is told of it.
#[test]
fn the_board_is_read_in_the_checkout_under_its_own_plan_root() {
    let world = World::new();
    let clone = world.widget();
    let out = world.stranded(&["--dry-run"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let calls = world.read("calls.log");
    assert!(
        calls.contains("greenbelay board --since 14d --json\n"),
        "{calls}"
    );
    assert!(!calls.contains("greenbelay board --repo"), "{calls}");
    let env = calls
        .lines()
        .find_map(|line| line.strip_prefix("board-env "))
        .expect("the board ran");
    let (cwd, root) = env.split_once('|').expect("both");
    let checkout = clone.canonicalize().expect("clone");
    assert_eq!(Path::new(cwd), checkout);
    assert_eq!(Path::new(root).canonicalize().expect("root"), checkout);
    assert!(calls.contains("gh-env unset"), "{calls}");
    let said = text(&out.stderr);
    assert!(said.contains("widget: reading pull requests"), "{said}");
}

#[test]
fn an_empty_board_is_no_row_unless_words_come_with_it() {
    let world = World::new();
    world.repository("widget");
    let board = world.path("boards").join("widget");
    std::fs::write(&board, "[]\n").expect("board");
    let out = world.stranded(&["--json", "--dry-run"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let rows: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(rows, json!([]));

    world.script(
        "greenbelay",
        "#!/bin/sh\necho 'cannot read the repository' >&2\necho '[]'\n",
    );
    let out = world.stranded(&["--json", "--dry-run"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    let said = text(&out.stderr);
    assert!(
        said.contains("widget: greenbelay board: cannot read the repository"),
        "{said}"
    );
}

#[test]
fn unreadable_launch_records_are_said_once_for_two_ticket_branches() {
    let world = World::new();
    let clone = world.repository("widget");
    world.pushed(&clone, "prog/p/t1");
    world.pushed(&clone, "prog/p/t2");
    world.board("widget", &["prog/p/t1", "prog/p/t2"]);
    std::fs::create_dir_all(world.path("state")).expect("state");
    std::fs::write(world.path("state/launches"), "not a directory").expect("launches");
    let out = world.stranded(&["--dry-run", "--quiet"]);
    let said = text(&out.stderr);
    let line = "greenlift: stranded: widget: launch records of p: ";
    assert_eq!(said.matches(line).count(), 1, "{said}");
}

/// Two repositories, each with two pushed ticket branches.
fn two_repositories_with_ticket_branches() -> World {
    let world = World::new();
    // A worktree is named after its branch alone: no two branches share a name.
    for (repo, branches) in [
        ("widget", ["prog/p/t1", "prog/p/t2"]),
        ("gadget", ["prog/p/t3", "prog/p/t4"]),
    ] {
        let clone = world.repository(repo);
        for branch in branches {
            world.pushed(&clone, branch);
        }
        world.board(repo, &branches);
    }
    std::fs::create_dir_all(world.path("state")).expect("state");
    world
}

/// How many whole lines of `said` are `wanted`.
fn times_said(said: &str, wanted: &str) -> usize {
    said.lines().filter(|line| *line == wanted).count()
}

#[test]
fn each_skipped_launch_record_is_said_once_a_pass_whatever_quiet_says() {
    let world = two_repositories_with_ticket_branches();
    let launches = world.path("state/launches");
    std::fs::create_dir_all(&launches).expect("launches");
    let broken = ["aa01.launch.json", "aa02.launch.json"].map(|name| launches.join(name));
    for record in &broken {
        std::fs::write(record, "not json").expect("record");
    }

    let out = world.stranded(&["--quiet", "--dry-run"]);
    let said = text(&out.stderr);
    for record in &broken {
        let wanted = format!(
            "greenlift: stranded: skipped launch record {}: not read: expected ident at line 1 \
             column 2; a ticket with no readable record waits",
            record.display()
        );
        assert_eq!(times_said(&said, &wanted), 1, "{wanted}\n{said}");
    }
}

/// Which read of origin, or of the forge, a stranded step hangs on.
#[derive(Clone, Copy)]
enum StepRead {
    BaseFetch,
    HeadListing,
    RunList,
}

/// Runs `programme stranded --yes`, waits until a stub has written its pid
/// to `hung`, calls `before_signal`, sends `signal` to greenlift alone, and
/// asserts it exits 128 + `signal` within 5 s and every pid in `hung` is gone within
/// 2 s more; greenlift's stderr.
fn signal_once_hung(world: &World, signal: libc::c_int, before_signal: impl FnOnce()) -> String {
    signal_hung(world, (signal, 1), before_signal)
}

/// [`signal_once_hung`] sending `signal` `times` times, 200 ms apart.
fn signal_hung(
    world: &World,
    (signal, times): (libc::c_int, u32),
    before_signal: impl FnOnce(),
) -> String {
    signal_hung_with(world, (signal, times), |_| {}, before_signal)
}

/// [`signal_hung`] with `configure` adding arguments or environment to the
/// command first.
fn signal_hung_with(
    world: &World,
    (signal, times): (libc::c_int, u32),
    configure: impl FnOnce(&mut std::process::Command),
    before_signal: impl FnOnce(),
) -> String {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let file = |name: &str| std::fs::File::create(world.path(name)).expect("output");
    let mut command = world.command(BIN);
    command
        .args(["programme", "stranded", "--yes"])
        .current_dir(&*world.root)
        .stdin(Stdio::null())
        .stdout(file("stdout"))
        .stderr(file("stderr"));
    configure(&mut command);
    // SAFETY: `signal` is async-signal-safe, and nothing else runs between
    // the fork and the exec.
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            Ok(())
        });
    }
    let mut child = command.spawn().expect("greenlift runs");
    let deadline = Instant::now() + Duration::from_secs(60);
    while world.read("hung").is_empty() {
        assert!(
            child.try_wait().expect("wait").is_none() && Instant::now() < deadline,
            "nothing hung: {}",
            world.read("stderr")
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    before_signal();
    let pid = i32::try_from(child.id()).expect("pid");
    // SAFETY: `kill` takes plain integers and touches no memory.
    assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
    let signalled = Instant::now();
    for _ in 1..times {
        std::thread::sleep(Duration::from_millis(200));
        // SAFETY: as above; the process may already have ended.
        unsafe { libc::kill(pid, signal) };
    }
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait") {
            break status;
        }
        if signalled.elapsed() > Duration::from_secs(5) {
            let _ = child.kill(); // the assertion below reports it
            break child.wait().expect("wait");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let said = world.read("stderr");
    assert_eq!(status.code(), Some(128 + signal), "{said}");
    let deadline = Instant::now() + Duration::from_secs(2);
    for pid in world.read("hung").lines() {
        let pid: i32 = pid.parse().expect("pid");
        // SAFETY: signal 0 sends nothing.
        while unsafe { libc::kill(pid, 0) } == 0 {
            assert!(Instant::now() < deadline, "{pid} is still alive: {said}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    said
}

/// `programme stranded --yes` signalled by its pid alone while the step's
/// `read` hangs: it exits 130 within 5 s, leaves no hung process, starts
/// neither ship nor rerun and records no failure.
fn a_signal_during_a_hung_step_read_defers(read: StepRead) {
    let world = World::new();
    world.widget();
    let hung = world.path("hung");
    let hang = format!("echo $$ >> '{}'; exec sleep 60", hung.display());
    let pattern = match read {
        StepRead::BaseFetch => Some("fetch origin main"),
        StepRead::HeadListing => Some("ls-remote origin refs/heads/chore/green"),
        StepRead::RunList => None,
    };
    if let Some(pattern) = pattern {
        let real = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
            .map(|dir| dir.join("git"))
            .find(|git| git.is_file())
            .expect("git on PATH");
        world.script(
            "git",
            &format!(
                "#!/bin/sh\nif [ \"$*\" = '{pattern}' ]; then {hang}; fi\nexec '{}' \"$@\"\n",
                real.display()
            ),
        );
    } else {
        world.script(
            "greengate",
            &format!(
                "#!/bin/sh\necho \"greengate $*\" >> '{}'\n\
                 case $1 in\nci) exit 10 ;;\n*) exit 1 ;;\nesac\n",
                world.path("calls.log").display()
            ),
        );
        world.script(
            "gh",
            &format!(
                "#!/bin/sh\ncase \"$1 $2\" in\n'pr list') cat '{}/pulls/'\"${{4##*/}}\" ;;\n\
                 'pr view') echo '{{\"statusCheckRollup\":[{{\"status\":\"COMPLETED\",\"conclusion\":\"CANCELLED\"}}]}}' ;;\n\
                 'run list') {hang} ;;\n*) echo \"gh $*\" >> '{}' ;;\nesac\n",
                world.root.display(),
                world.path("calls.log").display()
            ),
        );
    }
    let said = signal_once_hung(&world, libc::SIGINT, || {});
    world.assert_nothing_mutated();
    assert!(!said.contains("failed"), "{said}");
    let ledger: Value =
        serde_json::from_str(&world.read("state/orchestrator/stranded.json")).expect("ledger");
    assert_eq!(ledger["repos"]["widget"]["failed"], json!({}), "{ledger}");
}

#[test]
fn a_sigint_during_a_merge_step_s_base_fetch_defers_it() {
    a_signal_during_a_hung_step_read_defers(StepRead::BaseFetch);
}

#[test]
fn a_sigint_during_the_head_listing_before_a_step_defers_it() {
    a_signal_during_a_hung_step_read_defers(StepRead::HeadListing);
}

#[test]
fn a_sigint_during_a_rerun_step_s_run_list_defers_it() {
    a_signal_during_a_hung_step_read_defers(StepRead::RunList);
}

/// A stderr whose reader has gone: every write to it fails with `EPIPE`.
fn closed_pipe() -> std::process::Stdio {
    let (reader, writer) = std::io::pipe().expect("pipe");
    drop(reader);
    writer.into()
}

/// `stranded --dry-run` with `floor`, after `before`, once with stderr open and
/// once closed: the same status and stdout. The open run's stderr.
fn a_closed_stderr_changes_nothing(world: &World, floor: &str, before: &dyn Fn()) -> String {
    let command = || {
        before();
        let mut command = world.command(BIN);
        command
            .args(["programme", "stranded", "--dry-run"])
            .env("GREENLIFT_DISK_FLOOR_GIB", floor)
            .current_dir(&*world.root);
        command
    };
    let open = command().output().expect("greenlift runs");
    let said = text(&open.stderr);
    assert_eq!(open.status.code(), Some(0), "{said}");
    let closed = command()
        .stderr(closed_pipe())
        .output()
        .expect("greenlift runs");
    assert_eq!(closed.status.code(), Some(0), "{said}");
    assert_eq!(text(&closed.stdout), text(&open.stdout));
    said
}

#[test]
fn a_closed_stderr_does_not_change_a_pass_that_notes_the_pulls_cache() {
    let world = World::new();
    let clone = world.repository("widget");
    world.pushed(&clone, "chore/x");
    world.board("widget", &["chore/x"]);
    let url = "git@git.example.org:acme/widget.git";
    world.git(&clone, &["config", "remote.origin.url", url]);
    // Forgejo's empty list, then the count `-w` adds.
    world.script("curl", "#!/bin/sh\nprintf '[]\\n0'\n");
    let cache = world.path("state/orchestrator/stranded-pulls/git.example.org/acme/widget.json");
    std::fs::create_dir_all(cache.parent().expect("parent")).expect("dirs");

    // A listing repairs the file: each run needs it corrupt again.
    let said = a_closed_stderr_changes_nothing(&world, "1", &|| {
        std::fs::write(&cache, "not json").expect("cache");
    });
    assert!(
        said.contains("greenlift: stranded: widget: pull request cache "),
        "{said}"
    );
}

#[test]
fn a_closed_stderr_does_not_change_a_pass_under_a_bad_floor() {
    let world = World::new();
    world.widget();
    let said = a_closed_stderr_changes_nothing(&world, "plenty", &|| {});
    assert!(said.contains("GREENLIFT_DISK_FLOOR_GIB"), "{said}");
}

/// The `*.lock` files under `git_dir`'s top level and its `refs/`, where a
/// fetch takes its locks.
fn locks_under(git_dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![(git_dir.to_path_buf(), false), (git_dir.join("refs"), true)];
    while let Some((dir, recurse)) = pending.pop() {
        for path in std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
        {
            if path.is_dir() {
                if recurse {
                    pending.push((path, true));
                }
            } else if path.extension().is_some_and(|e| e == "lock") {
                found.push(path);
            }
        }
    }
    found
}

/// A first `signal` while the board fetch holds its ref locks (a
/// `reference-transaction` hook holds them at `prepared`): greenlift exits
/// 128 + `signal`, git removes its locks, and the next fetch works. A SIGKILL
/// there leaves `refs/remotes/origin/<branch>.lock`.
fn a_signal_while_the_board_fetch_holds_its_ref_locks_leaves_no_lock(signal: libc::c_int) {
    let world = World::new();
    let clone = world.widget();
    // The fetch must write a ref, so it takes that ref's lock.
    world.git(
        &clone,
        &["update-ref", "-d", "refs/remotes/origin/chore/green"],
    );
    let hung = world.path("hung");
    let hook = clone.join(".git/hooks/reference-transaction");
    std::fs::create_dir_all(hook.parent().expect("hooks")).expect("hooks dir");
    std::fs::write(
        &hook,
        format!(
            "#!/bin/sh\n[ \"$1\" = prepared ] || exit 0\necho $$ >> '{}'\nexec sleep 60\n",
            hung.display()
        ),
    )
    .expect("hook");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let git_dir = clone.join(".git");
    let said = signal_once_hung(&world, signal, || {
        let held = locks_under(&git_dir);
        assert!(
            held.iter().any(|lock| lock.ends_with("chore/green.lock")),
            "the hook runs while the fetch holds the ref's lock: {held:?}"
        );
    });
    assert!(
        said.contains("greenlift: interrupted; no further step was started"),
        "{said}"
    );
    assert!(
        !said.contains("next:") && !said.contains("failed"),
        "{said}"
    );
    assert_eq!(locks_under(&git_dir), Vec::<PathBuf>::new(), "{said}");
    std::fs::remove_file(&hook).expect("hook removed");
    world.git(&clone, &["fetch", "-q", "origin"]);
    world.assert_nothing_mutated();
}

#[test]
fn a_sigint_while_the_board_fetch_holds_its_ref_locks_leaves_no_lock() {
    a_signal_while_the_board_fetch_holds_its_ref_locks_leaves_no_lock(libc::SIGINT);
}

#[test]
fn a_sigterm_while_the_board_fetch_holds_its_ref_locks_leaves_no_lock() {
    a_signal_while_the_board_fetch_holds_its_ref_locks_leaves_no_lock(libc::SIGTERM);
}

/// A `git` in the stub `PATH` whose board fetch takes the ref lock of
/// `chore/green` and ignores SIGTERM and SIGINT, so only a SIGKILL ends it
/// and git gets no chance to remove the lock.
fn a_git_that_ignores_sigterm_in_its_fetch(world: &World, clone: &Path) -> PathBuf {
    a_git_that_ignores_sigterm_in_its_fetch_after(world, clone, "")
}

/// [`a_git_that_ignores_sigterm_in_its_fetch`] that runs the shell lines
/// `first` before anything else.
fn a_git_that_ignores_sigterm_in_its_fetch_after(
    world: &World,
    clone: &Path,
    first: &str,
) -> PathBuf {
    let real = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .map(|dir| Path::new(dir).join("git"))
        .find(|path| path.is_file())
        .expect("git on PATH");
    world.git(
        clone,
        &["update-ref", "-d", "refs/remotes/origin/chore/green"],
    );
    let hung = world.path("hung");
    world.script(
        "git",
        &format!(
            "#!/bin/sh\n{first}if [ \"$1 $2 $3\" = 'fetch origin --prune' ]; then\n\
             touch \"$('{real}' rev-parse --git-common-dir)/refs/remotes/origin/chore/green.lock\"\n\
             trap '' TERM INT\necho $$ >> '{hung}'\nwhile :; do sleep 1; done\nfi\n\
             exec '{real}' \"$@\"\n",
            real = real.display(),
            hung = hung.display()
        ),
    );
    clone.join(".git")
}

/// `times` SIGINTs while a board fetch that ignores SIGTERM holds its ref lock:
/// the pass kills it past its grace (or at the second signal), and clears the
/// lock that leaves, so the next fetch works.
fn a_killed_board_fetch_leaves_no_lock(times: u32) {
    let world = World::new();
    let clone = world.widget();
    let git_dir = a_git_that_ignores_sigterm_in_its_fetch(&world, &clone);
    let said = signal_hung(&world, (libc::SIGINT, times), || {
        let held = locks_under(&git_dir);
        assert!(
            held.iter().any(|lock| lock.ends_with("chore/green.lock")),
            "the fetch holds the ref's lock: {held:?}"
        );
    });
    assert!(
        said.contains("greenlift: interrupted; no further step was started"),
        "{said}"
    );
    assert_eq!(locks_under(&git_dir), Vec::<PathBuf>::new(), "{said}");
    std::fs::remove_file(world.path("bin/git")).expect("wrapper removed");
    world.git(&clone, &["fetch", "-q", "origin"]);
}

#[test]
fn a_fetch_that_outlasts_the_grace_leaves_no_lock() {
    a_killed_board_fetch_leaves_no_lock(1);
}

#[test]
fn a_second_signal_during_the_grace_leaves_no_lock() {
    a_killed_board_fetch_leaves_no_lock(2);
}

/// Two SIGINTs kill the board fetch, and the test seam sends a third as the
/// lock sweep starts: the pass still removes the lock, exits 130, and says
/// that the sweep runs and that a repeat waits for it.
#[test]
fn a_third_signal_during_the_lock_sweep_leaves_no_lock() {
    let world = World::new();
    let clone = world.widget();
    let git_dir = a_git_that_ignores_sigterm_in_its_fetch(&world, &clone);
    let said = signal_hung_with(
        &world,
        (libc::SIGINT, 2),
        |command| {
            command.env("GREENLIFT_TEST_SIGNAL_IN_LOCK_SWEEP", "INT");
        },
        || {},
    );
    assert!(
        said.contains(
            "greenlift: stranded: widget: clearing the stopped fetch's locks; \
             a repeated signal waits\n"
        ),
        "{said}"
    );
    assert!(
        said.contains("greenlift: interrupted; no further step was started"),
        "{said}"
    );
    assert_eq!(locks_under(&git_dir), Vec::<PathBuf>::new(), "{said}");
    std::fs::remove_file(world.path("bin/git")).expect("wrapper removed");
    world.git(&clone, &["fetch", "-q", "origin"]);
}

/// Under `--quiet`, a ref lock the sweep cannot remove is still said, with
/// what to do about it. The lock is a directory named `packed-refs.lock`,
/// which `remove_file` refuses whoever runs it, root included.
#[test]
fn a_lock_that_stays_is_said_under_quiet() {
    let world = World::new();
    let clone = world.widget();
    let git_dir = a_git_that_ignores_sigterm_in_its_fetch(&world, &clone);
    let stuck = git_dir.join("packed-refs.lock");
    let said = signal_hung_with(
        &world,
        (libc::SIGINT, 1),
        |command| {
            command.arg("--quiet");
        },
        || std::fs::create_dir(&stuck).expect("a lock that cannot be removed"),
    );
    let sweep = said
        .find("greenlift: stranded: widget: clearing the stopped fetch's locks")
        .unwrap_or_else(|| panic!("the sweep line under --quiet: {said}"));
    let stays = said
        .find("greenlift: stranded: widget: a lock stays: ")
        .unwrap_or_else(|| panic!("the warning under --quiet: {said}"));
    let hint = "greenlift: stranded: widget: if the next fetch fails with \"cannot lock ref\"";
    let hinted = said
        .find(hint)
        .unwrap_or_else(|| panic!("the hint under --quiet: {said}"));
    assert!(sweep < stays && stays < hinted, "{said}");
    assert_eq!(said.matches(hint).count(), 1, "{said}");
    assert!(
        !said.contains("fetching origin"),
        "--quiet is in force: {said}"
    );
    assert!(stuck.is_dir(), "{said}");
    assert_eq!(locks_under(&git_dir), Vec::<PathBuf>::new(), "{said}");
}

/// When the git directory of a killed board fetch could not be read, that is
/// said with its cause and the hint, whatever `--quiet` says, and no sweep
/// runs.
#[test]
fn a_killed_fetch_whose_git_dir_is_unknown_says_so_and_sweeps_nothing() {
    let world = World::new();
    let clone = world.widget();
    // The stub's own `rev-parse` runs the real git, not this line.
    let git_dir = a_git_that_ignores_sigterm_in_its_fetch_after(
        &world,
        &clone,
        "if [ \"$*\" = 'rev-parse --git-common-dir' ]; then exit 128; fi\n",
    );
    let lock = git_dir.join("refs/remotes/origin/chore/green.lock");
    let said = signal_hung_with(
        &world,
        (libc::SIGINT, 1),
        |command| {
            command.arg("--quiet");
        },
        || assert!(lock.is_file(), "the fetch holds the ref's lock"),
    );
    let warning = "greenlift: stranded: widget: could not look for locks the stopped \
                   fetch left: git rev-parse exit 128";
    let hint = "greenlift: stranded: widget: if the next fetch fails with \"cannot lock ref\"";
    for wanted in [warning, hint] {
        assert_eq!(said.matches(wanted).count(), 1, "{wanted}: {said}");
    }
    assert!(said.find(warning) < said.find(hint), "{said}");
    assert!(
        !said.contains("clearing the stopped fetch's locks"),
        "{said}"
    );
    assert!(lock.is_file(), "{said}");
}

/// `signal` while the `git rev-parse --git-common-dir` before the board fetch
/// hangs: greenlift exits 128 + `signal` and starts no fetch.
fn a_signal_during_the_board_fetch_s_rev_parse_starts_no_fetch(signal: libc::c_int) {
    let world = World::new();
    world.widget();
    let real = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .expect("git on PATH");
    world.script(
        "git",
        &format!(
            "#!/bin/sh\nif [ \"$*\" = 'rev-parse --git-common-dir' ]; then\n\
             echo $$ >> '{hung}'; exec sleep 60\nfi\n\
             case \" $* \" in *' fetch '*) echo \"$*\" >> '{fetches}' ;; esac\n\
             exec '{real}' \"$@\"\n",
            hung = world.path("hung").display(),
            fetches = world.path("fetches").display(),
            real = real.display()
        ),
    );
    let said = signal_once_hung(&world, signal, || {});
    for wanted in [
        // The hung call is the one before the board fetch.
        "widget: fetching origin",
        "greenlift: interrupted; no further step was started",
    ] {
        assert!(said.contains(wanted), "{wanted}: {said}");
    }
    for unwanted in ["failed", "next:", "could not look for locks"] {
        assert!(!said.contains(unwanted), "{unwanted}: {said}");
    }
    assert_eq!(world.read("fetches"), "", "{said}");
    world.assert_nothing_mutated();
}

#[test]
fn a_sigint_during_the_board_fetch_s_rev_parse_starts_no_fetch() {
    a_signal_during_the_board_fetch_s_rev_parse_starts_no_fetch(libc::SIGINT);
}

#[test]
fn a_sigterm_during_the_board_fetch_s_rev_parse_starts_no_fetch() {
    a_signal_during_the_board_fetch_s_rev_parse_starts_no_fetch(libc::SIGTERM);
}

#[test]
fn a_repository_name_with_control_characters_splits_no_stderr_line() {
    let world = World::new();
    let plain = world.repository("widget");
    let odd = "al\npha\r\u{1b}";
    let clone = world.path("repos").join(odd);
    std::fs::rename(plain, &clone).expect("rename");
    // The board fails too, so a failure and its `next:` carry the name.
    world.script(
        "greenbelay",
        "#!/bin/sh\necho 'cannot read the repository' >&2\necho '[]'\n",
    );

    let out = world.stranded(&["--dry-run"]);
    let said = text(&out.stderr);
    assert!(!said.contains('\u{1b}') && !said.contains('\r'), "{said:?}");
    for line in said.lines().filter(|line| !line.is_empty()) {
        assert!(
            line.starts_with("greenlift:") || line.starts_with("next:"),
            "{line:?} in {said:?}"
        );
    }
    let shown = "al\\npha\\r\\u{1b}";
    for wanted in [
        format!("greenlift: stranded: {shown}: fetching origin\n"),
        format!("greenlift: stranded: {shown}: greenbelay board: cannot read the repository\n"),
    ] {
        assert!(said.contains(&wanted), "{wanted:?} in {said:?}");
    }
    assert!(
        said.lines().any(|line| line.starts_with("next: ")
            && line.contains(shown)
            && line.ends_with("  # escaped, not runnable as pasted")),
        "{said:?}"
    );
}
