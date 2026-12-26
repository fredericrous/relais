use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_core::test_support::{temp_dir, TempDir};

use super::*;
use crate::programme::reap::push::marker_path;
use crate::programme::reap::{Out, Real, Runner};
use crate::programme::stranded::board::{parse_board, SessionRecord};
use crate::programme::stranded::probe::{probe, Inputs};

const NOW: i64 = 1_000_000;
const GITHUB: &str = "git@github.com:acme/widget.git";
const FORGEJO: &str = "git@git.example.org:acme/widget.git";

fn sh(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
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

/// An origin and its clone on `main`.
struct World {
    root: TempDir,
    clone: PathBuf,
}

impl World {
    fn new() -> Self {
        let root = temp_dir("stranded-pass");
        let clone = root.join("widget");
        sh(&root, &["init", "--bare", "-b", "main", "origin.git"]);
        sh(&root, &["clone", "origin.git", "widget"]);
        sh(&clone, &["checkout", "-B", "main"]);
        // A rebase in a throwaway worktree needs an identity.
        sh(&clone, &["config", "user.name", "t"]);
        sh(&clone, &["config", "user.email", "t@t"]);
        sh(&clone, &["config", "commit.gpgsign", "false"]);
        let world = Self { root, clone };
        world.commit(&world.clone, "a.txt", "a\n");
        sh(&world.clone, &["push", "-u", "origin", "main"]);
        sh(&world.clone, &["remote", "set-head", "origin", "main"]);
        world
    }

    fn commit(&self, dir: &Path, file: &str, text: &str) -> String {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(path, text).expect("write");
        sh(dir, &["add", file]);
        sh(dir, &["commit", "-m", &format!("add {file}")]);
        sh(dir, &["rev-parse", "HEAD"])
    }

    fn worktree(&self, name: &str) -> PathBuf {
        self.root.join(format!("wt-{}", name.replace('/', "-")))
    }

    /// A branch in its own worktree, cut from `origin/main`, with one commit.
    fn branch(&self, name: &str, file: &str) -> String {
        let path = self.worktree(name);
        let at = path.to_str().expect("utf8");
        let args = [
            "worktree",
            "add",
            "--no-track",
            "-b",
            name,
            at,
            "origin/main",
        ];
        sh(&self.clone, &args);
        self.commit(&path, file, name)
    }

    fn pushed(&self, name: &str, file: &str) -> String {
        let head = self.branch(name, file);
        sh(&self.worktree(name), &["push", "origin", name]);
        head
    }

    fn advance_main(&self, file: &str, text: &str) {
        self.commit(&self.clone, file, text);
        sh(&self.clone, &["push", "origin", "main"]);
    }

    fn on_origin(&self, branch: &str) -> String {
        let full = format!("refs/heads/{branch}");
        sh(&self.clone, &["ls-remote", "origin", &full])
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// Stores a passing review of the tree of `head`, as the stub names it.
    fn review(&self, head: &str) {
        let tree = sh(&self.clone, &["rev-parse", &format!("{head}^{{tree}}")]);
        let store = self.root.join("by-tree/widget");
        std::fs::create_dir_all(&store).expect("store");
        let file = store.join(format!("{tree:0<64}.json"));
        std::fs::write(file, r#"{"verdict":"approve"}"#).expect("verdict");
    }

    fn scratch(&self) -> PathBuf {
        self.root.join("scratch")
    }

    fn assert_nothing_left(&self) {
        let salvage = sh(&self.clone, &["branch", "--list", "greenlift-salvage/*"]);
        assert_eq!(salvage, "", "no salvage branch");
        let listed = sh(&self.clone, &["worktree", "list", "--porcelain"]);
        assert!(!listed.contains("/scratch/"), "{listed}");
    }
}

/// Real git; the forge and the tools are scripted.
#[derive(Default)]
struct Stub {
    remote: &'static str,
    prs: RefCell<Vec<serde_json::Value>>,
    /// The conclusion of the one check of a red PR.
    rollup: &'static str,
    ci_exit: i32,
    ship_exit: i32,
    /// What the dry run says instead of the branch's own ref.
    dst: Option<&'static str>,
    refuse_land_of: Option<&'static str>,
    busy: Option<PathBuf>,
    calls: RefCell<Vec<String>>,
}

fn answer(code: i32, stdout: impl Into<String>, stderr: &str) -> Result<Out, String> {
    Ok(Out {
        code,
        stdout: stdout.into(),
        stderr: stderr.into(),
    })
}

impl Stub {
    /// `greengate land`: pushes HEAD to the upstream's branch, else its own.
    fn land(&self, args: &[&str], cwd: &Path) -> Result<Out, String> {
        let current = sh(cwd, &["rev-parse", "--abbrev-ref", "HEAD"]);
        let key = format!("branch.{current}.merge");
        let upstream = Real.run(
            "git",
            &["config", "--get", &key],
            cwd,
            Duration::from_secs(9),
        )?;
        let dst = match upstream.stdout.trim() {
            "" => format!("refs/heads/{current}"),
            merge => merge.to_string(),
        };
        if args.contains(&"--dry-run") {
            let dst = self.dst.map_or(dst, str::to_string);
            return answer(0, serde_json::json!({ "dst": dst }).to_string(), "");
        }
        if self.refuse_land_of.is_some_and(|name| dst.ends_with(name)) {
            return answer(3, "", "hint\ngate refused\n\n");
        }
        let spec = format!("HEAD:{dst}");
        let mut push = vec!["push", "-q"];
        if args.contains(&"--force") {
            push.push("--force-with-lease");
        }
        push.extend(["origin", &spec]);
        sh(cwd, &push);
        answer(0, "{}", "")
    }

    fn gh(&self, args: &[&str]) -> Result<Out, String> {
        match args {
            ["pr", "list", ..] => {
                let prs = serde_json::Value::from(self.prs.borrow().clone());
                answer(0, prs.to_string(), "")
            }
            ["pr", "create", ..] => answer(0, "https://github.com/acme/widget/pull/41\n", ""),
            ["pr", "view", ..] => {
                let checks = serde_json::json!({"statusCheckRollup": [
                    {"status": "COMPLETED", "conclusion": self.rollup}
                ]});
                answer(0, checks.to_string(), "")
            }
            ["run", "list", ..] => answer(
                0,
                r#"[{"databaseId":7,"conclusion":"cancelled"},{"databaseId":8,"conclusion":"success"}]"#,
                "",
            ),
            ["run", "rerun", ..] => answer(0, "", ""),
            other => Err(format!("unexpected gh {other:?}")),
        }
    }

    fn calls_holding(&self, mark: &str) -> Vec<String> {
        self.calls
            .borrow()
            .iter()
            .filter(|call| call.contains(mark))
            .cloned()
            .collect()
    }
}

impl Runner for Stub {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, String> {
        self.calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        match program {
            "git" if args.ends_with(&["remote", "get-url", "origin"]) => answer(0, self.remote, ""),
            "git" | "sh" => Real.run(program, args, cwd, wall),
            "env" => self.land(args, cwd),
            "gh" => self.gh(args),
            "curl" if args.contains(&"POST") => answer(
                0,
                r#"{"number":42,"html_url":"https://git.example.org/acme/widget/pulls/42"}"#,
                "",
            ),
            "curl" => answer(0, "[]", ""),
            "greengate" if args.first() == Some(&"ship") => answer(self.ship_exit, "", "ship\n"),
            "greengate" => answer(self.ci_exit, "", ""),
            "greenbelay" => {
                let tree = sh(cwd, &["rev-parse", &format!("{}^{{tree}}", args[1])]);
                answer(0, format!("{tree:0<64}\n"), "")
            }
            "lsof" => match &self.busy {
                Some(path) => answer(0, format!("p77\nn{}\n", path.display()), ""),
                None => answer(1, "", ""),
            },
            other => Err(format!("unexpected {other}")),
        }
    }
}

fn stub() -> Stub {
    Stub {
        remote: GITHUB,
        ..Stub::default()
    }
}

fn pr(number: u64, branch: &str, head: &str) -> serde_json::Value {
    serde_json::json!({
        "number": number, "state": "OPEN", "headRefName": branch, "headRefOid": head,
        "isDraft": false, "mergeable": "MERGEABLE", "url": format!("u/{number}"),
        "body": "", "isCrossRepository": false,
    })
}

/// `branches` as the probe judges them, each with a gone owner.
fn probed(world: &World, stub: &Stub, ledger: &Repository, branches: &[&str]) -> Vec<Branch> {
    let entries: Vec<serde_json::Value> = branches
        .iter()
        .map(|branch| {
            serde_json::json!({"path": null, "branch": branch, "sessions": [],
                "owner": {"state": "gone", "session": "s-1"}, "pushed": null})
        })
        .collect();
    let board = serde_json::json!([{"path": world.clone, "worktrees": entries}]).to_string();
    let inputs = Inputs {
        repo_dir: &world.clone,
        board: &parse_board(&board, &world.clone).expect("board"),
        live_claim: &|_| Some(false),
        cause_closed: &|_| None,
        record: &|_| SessionRecord::Missing,
        ledger,
        review_dir: &world.root.join("by-tree"),
        netrc: &world.root.join("netrc"),
        now: NOW,
    };
    let mut found = probe(stub, &inputs).expect("probe").branches;
    found.retain(|branch| branches.contains(&branch.name.as_str()));
    found
}

/// What a pass came to.
struct Passed {
    report: Report,
    events: Vec<Line>,
    persisted: usize,
}

impl Passed {
    fn row(&self, branch: &str) -> &Row {
        self.report
            .rows
            .iter()
            .find(|row| row.branch == branch)
            .expect("row")
    }

    fn kinds(&self) -> Vec<&str> {
        self.events.iter().map(|line| line.kind.name()).collect()
    }
}

const LIVE: Options = Options {
    dry_run: false,
    rebase_allowed: true,
};

struct Setup<'a> {
    options: Options,
    claim: &'a dyn Fn(&str) -> Option<bool>,
    should_stop: &'a dyn Fn() -> bool,
    /// Every event line is lost on its way to the log.
    lose_events: bool,
}

impl Default for Setup<'_> {
    fn default() -> Self {
        Self {
            options: LIVE,
            claim: &|_| Some(false),
            should_stop: &|| false,
            lose_events: false,
        }
    }
}

fn pass_with(
    world: &World,
    stub: &Stub,
    ledger: &mut Repository,
    branches: Vec<Branch>,
    setup: &Setup<'_>,
) -> Passed {
    let actor = Actor {
        runner: stub,
        repo: "widget",
        repo_dir: &world.clone,
        scratch: &world.scratch(),
        marker_dir: &world.root.join("markers"),
        netrc: &world.root.join("netrc"),
        live_claim: setup.claim,
        now: NOW,
    };
    let mut events = Vec::new();
    let mut persisted = 0;
    let hooks = Hooks {
        should_stop: setup.should_stop,
        before_step: &|_, _| {},
        persist: &mut |_| {
            persisted += 1;
            Ok(())
        },
        emit: &mut |line| {
            if setup.lose_events {
                return Err("the log is full".into());
            }
            events.push(line.clone());
            Ok(())
        },
    };
    let report = run(&actor, branches, ledger, setup.options, hooks).expect("pass");
    assert_eq!(report.sweep_error, None);
    Passed {
        report,
        events,
        persisted,
    }
}

/// Probes, then runs one live pass.
fn pass(world: &World, stub: &Stub, ledger: &mut Repository, branches: &[&str]) -> Passed {
    let found = probed(world, stub, ledger, branches);
    pass_with(world, stub, ledger, found, &Setup::default())
}

#[test]
fn a_green_reviewed_pr_holding_the_base_is_shipped() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    world.review(&head);
    let stub = stub();
    stub.prs.borrow_mut().push(pr(5, "x", &head));
    let mut ledger = Repository::default();
    let passed = pass(&world, &stub, &mut ledger, &["x"]);
    assert_eq!(passed.row("x").outcome, Outcome::Done);
    assert_eq!(
        passed.events,
        [Line {
            kind: Event::Merged,
            at: NOW,
            repo: "widget".into(),
            branch: "x".into(),
            pr: Some(5),
            head,
            owner: Some("s-1".into()),
            reason: None,
        }]
    );
    assert_eq!(
        stub.calls_holding("greengate ship"),
        ["greengate ship 5 --wait 0 --json"]
    );
    assert_eq!(ledger.branches["x"].class, Class::Ready);
}

#[test]
fn ship_exits_are_not_yet_a_session_or_a_failure() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    world.review(&head);
    let shipped = |ship_exit: i32| {
        let stub = Stub {
            ship_exit,
            ..stub()
        };
        stub.prs.borrow_mut().push(pr(5, "x", &head));
        let passed = pass(&world, &stub, &mut Repository::default(), &["x"]);
        assert!(passed.events.is_empty());
        passed.row("x").clone()
    };
    for exit in [10, 11] {
        let row = shipped(exit);
        assert_eq!((row.outcome, row.class), (Outcome::Nothing, Class::Ready));
    }
    for exit in [1, 12] {
        let row = shipped(exit);
        assert!(matches!(row.outcome, Outcome::NeedsSession(_)), "{row:?}");
        assert!(matches!(row.class, Class::FailedTwice(_)), "{row:?}");
    }
    let row = shipped(13);
    assert!(matches!(row.outcome, Outcome::Failed(_)), "{row:?}");
    assert!(matches!(row.class, Class::BackingOff(_)), "{row:?}");
}

#[test]
fn a_green_branch_behind_is_rebased_landed_and_not_merged() {
    let world = World::new();
    let old = world.pushed("x", "x.txt");
    world.review(&old);
    world.advance_main("m.txt", "m");
    let stub = stub();
    stub.prs.borrow_mut().push(pr(5, "x", &old));
    let mut ledger = Repository::default();
    let passed = pass(&world, &stub, &mut ledger, &["x"]);
    assert_eq!(passed.row("x").outcome, Outcome::Done);
    assert_eq!(passed.kinds(), ["stranded_pushed"]);
    let new = world.on_origin("x");
    assert_ne!(new, old);
    assert_eq!(passed.events[0].head, new);
    assert!(stub.calls_holding("greengate ship").is_empty());
    world.assert_nothing_left();

    stub.prs.borrow_mut()[0] = pr(5, "x", &new);
    let next = probed(&world, &stub, &ledger, &["x"]);
    assert_eq!(next[0].head, new);
    assert!(next[0].facts.reviewed);
    assert_eq!(next[0].facts.unpushed, Some(false), "the old worktree");
    assert_eq!(next[0].class, Class::Ready);
}

#[test]
fn a_rebase_conflict_pushes_nothing_and_needs_a_session() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    world.review(&head);
    world.advance_main("x.txt", "other");
    let stub = stub();
    stub.prs.borrow_mut().push(pr(5, "x", &head));
    let mut ledger = Repository::default();
    let passed = pass(&world, &stub, &mut ledger, &["x"]);
    let row = passed.row("x");
    assert!(matches!(row.outcome, Outcome::NeedsSession(_)), "{row:?}");
    assert!(matches!(row.class, Class::FailedTwice(_)), "{row:?}");
    assert_eq!(world.on_origin("x"), head);
    assert!(stub.calls_holding("greengate land").is_empty());
    world.assert_nothing_left();
}

#[test]
fn an_unpushed_branch_is_pushed_from_its_worktree_or_a_throwaway() {
    let world = World::new();
    let head = world.branch("x", "x.txt");
    let loose = world.branch("loose", "l.txt");
    let gone = world.worktree("loose");
    sh(
        &world.clone,
        &["worktree", "remove", gone.to_str().expect("utf8")],
    );
    let stub = stub();
    let mut ledger = Repository::default();
    let first = pass(&world, &stub, &mut ledger, &["x"]);
    assert_eq!(first.kinds(), ["stranded_pushed"]);
    assert_eq!(world.on_origin("x"), head);
    let second = pass(&world, &stub, &mut ledger, &["loose"]);
    assert_eq!(second.kinds(), ["stranded_pushed"]);
    assert_eq!(world.on_origin("loose"), loose);
    world.assert_nothing_left();
}

#[test]
fn a_land_that_would_push_elsewhere_is_unsafe() {
    let world = World::new();
    world.branch("x", "x.txt");
    let stub = Stub {
        dst: Some("refs/heads/main"),
        ..stub()
    };
    let passed = pass(&world, &stub, &mut Repository::default(), &["x"]);
    let row = passed.row("x");
    assert!(matches!(row.outcome, Outcome::Unsafe(_)), "{row:?}");
    assert_eq!(row.class, Class::Unpushed, "no failure recorded");
    assert_eq!(world.on_origin("x"), "");
    assert_eq!(
        stub.calls_holding("greengate land"),
        ["env GIT_TERMINAL_PROMPT=0 greengate land --dry-run --json"]
    );
}

#[test]
fn a_refused_push_leaves_the_place_to_the_next_branch() {
    let world = World::new();
    let ticket = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"closed\"\n+++\n\n# A\n";
    world.advance_main("docs/programmes/p/a.md", ticket);
    world.branch("prog/p/a", "a1.txt");
    let other = world.branch("z", "z.txt");
    let stub = Stub {
        refuse_land_of: Some("prog/p/a"),
        ..stub()
    };
    let mut ledger = Repository::default();
    let branches = ["prog/p/a", "z"];
    let first = pass(&world, &stub, &mut ledger, &branches);
    let row = first.row("prog/p/a");
    assert!(
        matches!(&row.outcome, Outcome::Failed(why) if why.ends_with("gate refused")),
        "{row:?}"
    );
    assert_eq!(first.row("z").outcome, Outcome::Deferred);
    assert!(marker_path(&world.root.join("markers"), "p", "a").exists());

    let second = pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(second.row("prog/p/a").outcome, Outcome::Nothing);
    assert_eq!(second.row("z").outcome, Outcome::Done);
    assert_eq!(world.on_origin("z"), other);

    // f208's marker is honoured by a pass whose ledger never saw the failure.
    let third = pass(&world, &stub, &mut Repository::default(), &["prog/p/a"]);
    let row = third.row("prog/p/a");
    assert!(matches!(row.outcome, Outcome::Refused(_)), "{row:?}");
}

#[test]
fn a_pushed_branch_with_no_pr_gets_one_on_either_forge() {
    let gh = "gh pr create --repo acme/widget --head x --base main --title add x.txt \
              --body - add x.txt";
    for (remote, number, create) in [(GITHUB, 41, gh), (FORGEJO, 42, "curl ")] {
        let world = World::new();
        world.pushed("x", "x.txt");
        let stub = Stub { remote, ..stub() };
        let passed = pass(&world, &stub, &mut Repository::default(), &["x"]);
        assert_eq!(passed.kinds(), ["stranded_pr_opened"]);
        assert_eq!(passed.events[0].pr, Some(number));
        let calls = stub.calls.borrow();
        let made = calls
            .iter()
            .find(|c| c.contains("pr create") || c.contains("POST"))
            .expect("created");
        assert!(made.starts_with(create), "{made}");
        assert!(made.contains("greenlift tick"), "{made}");
    }
}

#[test]
fn cancelled_checks_are_rerun_once() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    let stub = Stub {
        ci_exit: 10,
        rollup: "CANCELLED",
        ..stub()
    };
    stub.prs.borrow_mut().push(pr(5, "x", &head));
    let mut ledger = Repository::default();
    let first = pass(&world, &stub, &mut ledger, &["x"]);
    assert_eq!(first.row("x").outcome, Outcome::Done);
    let again = pass(&world, &stub, &mut ledger, &["x"]);
    assert_eq!(again.row("x").class, Class::CancelledAgain);
    assert_eq!(
        stub.calls_holding("gh run rerun"),
        ["gh run rerun 7 --failed --repo acme/widget"]
    );
}

#[test]
fn a_hold_is_said_once_over_two_passes() {
    let world = World::new();
    world.pushed("x", "x.txt");
    std::fs::write(world.worktree("x").join("new.txt"), "n").expect("write");
    let stub = stub();
    let mut ledger = Repository::default();
    let first = pass(&world, &stub, &mut ledger, &["x"]);
    assert_eq!(first.kinds(), ["stranded_held"]);
    assert_eq!(first.events[0].reason.as_deref(), Some("uncommitted files"));
    let second = pass(&world, &stub, &mut ledger, &["x"]);
    assert!(second.events.is_empty());
}

#[test]
fn a_hold_whose_line_was_lost_is_said_on_the_next_pass() {
    let world = World::new();
    world.pushed("x", "x.txt");
    std::fs::write(world.worktree("x").join("new.txt"), "n").expect("write");
    let stub = stub();
    let mut ledger = Repository::default();
    let found = probed(&world, &stub, &ledger, &["x"]);
    let lossy = Setup {
        lose_events: true,
        ..Setup::default()
    };
    let first = pass_with(&world, &stub, &mut ledger, found, &lossy);
    assert!(first.events.is_empty());
    let second = pass(&world, &stub, &mut ledger, &["x"]);
    assert_eq!(second.kinds(), ["stranded_held"]);
}

#[test]
fn a_hold_on_an_open_tickets_branch_is_not_said_again_when_its_head_moves() {
    let world = World::new();
    let ticket = "docs/programmes/p/t.md";
    let front = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\n+++\n\n# T\n";
    std::fs::create_dir_all(world.clone.join("docs/programmes/p")).expect("dirs");
    world.commit(&world.clone, ticket, front);
    sh(&world.clone, &["push", "origin", "main"]);
    world.pushed("prog/p/t", "x.txt");
    let path = world.worktree("prog/p/t");
    std::fs::write(path.join("new.txt"), "n").expect("write");
    let stub = stub();
    let mut ledger = Repository::default();
    let first = pass(&world, &stub, &mut ledger, &["prog/p/t"]);
    assert_eq!(first.kinds(), ["stranded_held"]);
    world.commit(&path, "y.txt", "y");
    sh(&path, &["push", "origin", "prog/p/t"]);
    let second = pass(&world, &stub, &mut ledger, &["prog/p/t"]);
    assert_eq!(second.report.rows.len(), 1);
    assert!(second.events.is_empty(), "{:?}", second.events);
}

#[test]
fn a_busy_claimed_or_moved_branch_is_refused() {
    let world = World::new();
    world.branch("x", "x.txt");
    let mut ledger = Repository::default();
    let refused = |passed: Passed, why: &str| {
        let row = passed.row("x");
        assert!(
            matches!(&row.outcome, Outcome::Refused(found) if found.contains(why)),
            "{row:?}"
        );
        assert_eq!(row.class, Class::Unpushed, "no failure recorded");
    };

    let busy = Stub {
        busy: Some(world.worktree("x")),
        ..stub()
    };
    refused(pass(&world, &busy, &mut ledger, &["x"]), "process 77");

    let stub = stub();
    let found = probed(&world, &stub, &ledger, &["x"]);
    let claimed = Setup {
        claim: &|_| Some(true),
        ..Setup::default()
    };
    let passed = pass_with(&world, &stub, &mut ledger, found, &claimed);
    refused(passed, "live claim");

    let found = probed(&world, &stub, &ledger, &["x"]);
    world.commit(&world.worktree("x"), "more.txt", "m");
    let passed = pass_with(&world, &stub, &mut ledger, found, &Setup::default());
    refused(passed, "moved");
    assert_eq!(world.on_origin("x"), "");
}

#[test]
fn should_stop_ends_the_pass_before_the_next_step() {
    let world = World::new();
    world.pushed("a", "a1.txt");
    world.pushed("b", "b1.txt");
    let stub = stub();
    let mut ledger = Repository::default();
    let found = probed(&world, &stub, &ledger, &["a", "b"]);
    let asked = Cell::new(0);
    // Once for the sweep, once for the first step.
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 2
    };
    let setup = Setup {
        should_stop: &stop,
        ..Setup::default()
    };
    let passed = pass_with(&world, &stub, &mut ledger, found, &setup);
    assert_eq!(passed.row("a").outcome, Outcome::Done);
    assert_eq!(passed.row("b").outcome, Outcome::Deferred);
    assert_eq!(passed.events.len(), 1);
}

#[test]
fn a_dry_run_calls_no_mutating_command() {
    let world = World::new();
    world.branch("unpushed", "u.txt");
    world.pushed("nopr", "n.txt");
    let behind = world.pushed("behind", "b.txt");
    world.review(&behind);
    world.pushed("dirty", "d.txt");
    std::fs::write(world.worktree("dirty").join("new.txt"), "n").expect("write");
    world.advance_main("m.txt", "m");
    let stub = stub();
    stub.prs.borrow_mut().push(pr(5, "behind", &behind));
    let mut ledger = Repository::default();
    let branches = ["unpushed", "nopr", "behind", "dirty"];
    let found = probed(&world, &stub, &ledger, &branches);
    stub.calls.borrow_mut().clear();
    let dry = Setup {
        options: Options {
            dry_run: true,
            ..LIVE
        },
        ..Setup::default()
    };
    let passed = pass_with(&world, &stub, &mut ledger, found, &dry);
    for mutating in [
        "greengate land",
        "greengate ship",
        "gh pr create",
        "gh run",
        "POST",
        "git push",
        "git fetch",
        "git worktree",
        "git branch",
        "rebase",
    ] {
        assert_eq!(stub.calls_holding(mutating), Vec::<String>::new());
    }
    assert!(passed.events.is_empty());
    assert_eq!(passed.persisted, 0);
    assert_eq!(ledger, Repository::default());
    assert_eq!(passed.row("nopr").outcome, Outcome::WouldDo);
    assert_eq!(passed.row("dirty").outcome, Outcome::WouldDo);
    // One land a pass: the rebase takes it, the push waits.
    assert_eq!(passed.row("behind").outcome, Outcome::WouldDo);
    assert_eq!(passed.row("unpushed").outcome, Outcome::Deferred);
}

#[test]
fn what_a_killed_pass_left_is_removed() {
    let world = World::new();
    let left = world.scratch().join("widget/x");
    let at = left.to_str().expect("utf8");
    sh(
        &world.clone,
        &["worktree", "add", "-q", "-b", "greenlift-salvage/x", at],
    );
    sh(&world.clone, &["branch", "greenlift-salvage/orphan"]);
    pass(&world, &stub(), &mut Repository::default(), &[]);
    assert!(!left.exists());
    world.assert_nothing_left();
}
