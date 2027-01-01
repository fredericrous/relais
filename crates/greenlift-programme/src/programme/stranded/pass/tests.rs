use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_core::test_support::{temp_dir, TempDir};

use super::*;
use crate::programme::reap::push::marker_path;
use crate::programme::reap::{Out, ReadFailure, Real, Runner};
use crate::programme::stranded::board::{parse_board, SessionRecord};
use crate::programme::stranded::ledger::Judged;
use crate::programme::stranded::probe::{probe, Inputs};
use crate::programme::stranded::{Attempt, WaitFor};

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
    /// `(after, mark)`: once a call holding `after` was made, a read holding
    /// `mark` answers that a signal cut it.
    cut: Cell<Option<(&'static str, &'static str)>>,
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
    /// The exit of `ci wait` for one PR, over `ci_exit`.
    checks: RefCell<BTreeMap<u64, i32>>,
    /// Heads whose checks are still running.
    pending: RefCell<BTreeSet<String>>,
    /// `ship` merges the PR's branch into `main` on origin.
    merges: bool,
    ship_json: &'static str,
    /// The next answers of `merge_turn.py take`, then exit 0.
    takes: RefCell<VecDeque<Result<i32, &'static str>>>,
    leave_exit: i32,
    /// The ledger as last stored, and as it was when a land pushed.
    stored: RefCell<Repository>,
    at_land: RefCell<Vec<Repository>>,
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
        self.at_land.borrow_mut().push(self.stored.borrow().clone());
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

    /// `greengate ci wait --pr <n>`.
    fn ci(&self, args: &[&str]) -> Result<Out, String> {
        let number: u64 = args[3].parse().expect("a number");
        let head = self
            .prs
            .borrow()
            .iter()
            .find(|pr| pr["number"] == number)
            .and_then(|pr| pr["headRefOid"].as_str().map(str::to_string))
            .unwrap_or_default();
        let exit = match self.checks.borrow().get(&number) {
            Some(exit) => *exit,
            None if self.pending.borrow().contains(&head) => 75,
            None => self.ci_exit,
        };
        answer(exit, "", "")
    }

    /// `greengate ship <n>`: a merge commit on `main`, when `merges`.
    fn ship(&self, args: &[&str], cwd: &Path) -> Result<Out, String> {
        if self.merges {
            let number: u64 = args[1].parse().expect("a number");
            let mut prs = self.prs.borrow_mut();
            let pr = prs
                .iter_mut()
                .find(|pr| pr["number"] == number)
                .expect("an open PR");
            let branch = pr["headRefName"].as_str().expect("branch").to_string();
            sh(cwd, &["fetch", "-q", "origin"]);
            sh(cwd, &["merge", "-q", "--ff-only", "origin/main"]);
            let head = format!("origin/{branch}");
            sh(cwd, &["merge", "-q", "--no-ff", &head, "-m", "merge"]);
            sh(cwd, &["push", "-q", "origin", "main"]);
            pr["state"] = "MERGED".into();
        }
        answer(self.ship_exit, self.ship_json, "ship\n")
    }

    fn turn(&self, args: &[&str]) -> Result<Out, String> {
        if args[1] == "leave" {
            return answer(self.leave_exit, "left: not in line\n", "");
        }
        match self.takes.borrow_mut().pop_front().unwrap_or(Ok(0)) {
            Ok(0) => answer(0, "held: the turn\n", ""),
            Ok(75) => answer(75, "waiting: #9 holds the turn on main, 1 ahead\n", ""),
            Ok(10) => answer(10, "#5 is held by another worktree\n", ""),
            Ok(code) => answer(
                code,
                "",
                "merge_turn.py: cannot fetch the ref\nnext: git fetch origin\n",
            ),
            Err(why) => Err(why.to_string()),
        }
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
    fn fetch(&self, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, ReadFailure> {
        self.calls
            .borrow_mut()
            .push(format!("fetch: git {}", args.join(" ")));
        self.read("git", args, cwd, wall)
    }

    fn read(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        wall: Duration,
    ) -> Result<Out, ReadFailure> {
        let call = format!("{program} {}", args.join(" "));
        if let Some((after, mark)) = self.cut.get() {
            if call.contains(mark) && !self.calls_holding(after).is_empty() {
                return Err(ReadFailure::Interrupted);
            }
        }
        self.run(program, args, cwd, wall)
            .map_err(ReadFailure::Failed)
    }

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
            "greengate" if args.first() == Some(&"ship") => self.ship(args, cwd),
            "greengate" => self.ci(args),
            "python3" => self.turn(args),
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
        "body": "", "isCrossRepository": false, "baseRefName": "main",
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
        pulls_dir: &world.root.join("pulls-cache"),
        say: &|_| {},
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
    shared_primary: false,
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
        turn_script: &world.root.join("merge_turn.py"),
        live_claim: setup.claim,
        now: NOW,
    };
    let mut events = Vec::new();
    let mut persisted = 0;
    let hooks = Hooks {
        should_stop: setup.should_stop,
        before_step: &|_, _| {},
        persist: &mut |repository| {
            persisted += 1;
            stub.stored.replace(repository.clone());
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
fn the_merge_step_fetches_its_base_through_the_lock_sweep() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    world.review(&head);
    let stub = stub();
    stub.prs.borrow_mut().push(pr(5, "x", &head));
    let mut ledger = Repository::default();
    let fetches = stub.calls_holding("git fetch origin").len();
    let passed = pass(&world, &stub, &mut ledger, &["x"]);
    assert_eq!(passed.row("x").outcome, Outcome::Done);
    let fetched = stub.calls_holding("git fetch origin");
    let routed = stub.calls_holding("fetch: git fetch origin");
    assert!(!routed.is_empty(), "{fetched:?}");
    // Every `git fetch` the pass made went through `Runner::fetch`.
    assert_eq!(fetched.len() - fetches, 2 * routed.len(), "{fetched:?}");
}

#[test]
fn a_signal_after_the_reads_starts_no_ship() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    world.review(&head);
    let stub = stub();
    stub.prs.borrow_mut().push(pr(5, "x", &head));
    let mut ledger = Repository::default();
    let found = probed(&world, &stub, &ledger, &["x"]);
    let fetched = stub.calls_holding("git fetch origin").len();
    // The signal lands once the step's reads are done: it is seen only when
    // the merge step asks again, just before `ship`.
    let stop = || stub.calls_holding("git fetch origin").len() > fetched;
    let setup = Setup {
        should_stop: &stop,
        ..Setup::default()
    };
    let passed = pass_with(&world, &stub, &mut ledger, found, &setup);
    assert_eq!(passed.row("x").outcome, Outcome::Deferred);
    assert!(stub.calls_holding("greengate ship").is_empty());
    assert!(passed.events.is_empty());
    assert_eq!(stub.stored.borrow().in_flight, Some(5));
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
fn a_prog_branch_behind_under_a_shared_primary_is_held_and_never_force_pushed() {
    let world = World::new();
    let head = world.pushed("prog/p/t1", "x.txt");
    world.review(&head);
    world.advance_main("m.txt", "m");
    let stub = stub();
    stub.prs.borrow_mut().push(pr(5, "prog/p/t1", &head));
    let mut ledger = Repository::default();
    let found = probed(&world, &stub, &ledger, &["prog/p/t1"]);
    let setup = Setup {
        options: Options {
            shared_primary: true,
            ..LIVE
        },
        ..Setup::default()
    };
    let passed = pass_with(&world, &stub, &mut ledger, found, &setup);
    let row = passed.row("prog/p/t1");
    assert_eq!(row.outcome, Outcome::NeedsSession(NO_FORCE.to_string()));
    assert!(passed.events.is_empty());
    assert_eq!(world.on_origin("prog/p/t1"), head);
    assert!(stub.calls_holding("greengate land").is_empty());
    assert!(stub.calls_holding("--force").is_empty());
    world.assert_nothing_left();
}

#[test]
fn a_prog_branch_under_local_and_any_branch_under_a_shared_primary_are_rebased() {
    for (branch, shared_primary) in [("prog/p/t1", false), ("x", true)] {
        let world = World::new();
        let old = world.pushed(branch, "x.txt");
        world.review(&old);
        world.advance_main("m.txt", "m");
        let stub = stub();
        stub.prs.borrow_mut().push(pr(5, branch, &old));
        let mut ledger = Repository::default();
        let found = probed(&world, &stub, &ledger, &[branch]);
        let setup = Setup {
            options: Options {
                shared_primary,
                ..LIVE
            },
            ..Setup::default()
        };
        let passed = pass_with(&world, &stub, &mut ledger, found, &setup);
        assert_eq!(passed.row(branch).outcome, Outcome::Done, "{branch}");
        assert_ne!(world.on_origin(branch), old, "{branch}");
    }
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

impl World {
    /// The merge line of `main`: a script and the ref on origin.
    fn line(&self) {
        std::fs::write(self.root.join("merge_turn.py"), "").expect("script");
        sh(
            &self.clone,
            &["push", "-q", "origin", "main:refs/merge-turn/main"],
        );
    }

    /// Green reviewed PRs, numbered from 1, of branches `b1`, `b2`, ...
    fn green(&self, stub: &Stub, count: u64) -> Vec<String> {
        (1..=count)
            .map(|number| {
                let name = format!("b{number}");
                let head = self.pushed(&name, &format!("{name}.txt"));
                self.review(&head);
                stub.prs.borrow_mut().push(pr(number, &name, &head));
                name
            })
            .collect()
    }
}

/// The moves of the calls made to `merge_turn.py`: verb and PR.
fn turns(stub: &Stub) -> Vec<String> {
    stub.calls_holding("python3")
        .iter()
        .map(|call| {
            let words: Vec<&str> = call.split(' ').collect();
            let pr = words.iter().position(|word| *word == "--pr").expect("--pr");
            format!("{} {}", words[2], words[pr + 1])
        })
        .collect()
}

fn lands(stub: &Stub) -> usize {
    stub.calls_holding("greengate land --json --force").len()
}

/// Passes until no PR is open; rebased heads turn green one pass later.
/// `after` runs after each pass with its number.
fn until_quiet(
    world: &World,
    stub: &Stub,
    ledger: &mut Repository,
    branches: &[String],
    after: &dyn Fn(usize),
) -> usize {
    let branches: Vec<&str> = branches.iter().map(String::as_str).collect();
    for number in 1..=12 {
        pass(world, stub, ledger, &branches);
        after(number);
        stub.pending.borrow_mut().clear();
        let mut open = 0;
        for pr in stub.prs.borrow_mut().iter_mut() {
            if pr["state"] != "OPEN" {
                continue;
            }
            open += 1;
            let head = world.on_origin(pr["headRefName"].as_str().expect("branch"));
            if pr["headRefOid"] != head.as_str() {
                stub.pending.borrow_mut().insert(head.clone());
                pr["headRefOid"] = head.into();
            }
        }
        if open == 0 {
            return number;
        }
    }
    panic!(
        "the PRs never merged: {:?}",
        stub.calls_holding("greengate")
    );
}

#[test]
fn three_green_prs_behind_are_merged_with_one_rebase_each() {
    let world = World::new();
    world.line();
    let stub = Stub {
        merges: true,
        ..stub()
    };
    let branches = world.green(&stub, 3);
    world.advance_main("m.txt", "m");
    let mut ledger = Repository::default();
    let passes = until_quiet(&world, &stub, &mut ledger, &branches, &|_| {});
    assert!(passes <= 7, "{passes} passes");
    assert_eq!(stub.calls_holding("greengate ship").len(), 3);
    assert_eq!(lands(&stub), 3);
    assert_eq!(ledger.in_flight, None);
    world.assert_nothing_left();
}

#[test]
fn a_base_that_moves_under_the_pr_in_flight_rebases_it_alone_again() {
    let world = World::new();
    let stub = Stub {
        merges: true,
        ..stub()
    };
    let branches = world.green(&stub, 3);
    world.advance_main("m.txt", "m");
    let mut ledger = Repository::default();
    until_quiet(&world, &stub, &mut ledger, &branches, &|number| {
        if number == 1 {
            sh(&world.clone, &["fetch", "-q", "origin"]);
            world.advance_main("m2.txt", "m");
        }
    });
    let rebased: Vec<String> = stub
        .at_land
        .borrow()
        .iter()
        .map(|stored| format!("{:?}", stored.in_flight))
        .collect();
    assert_eq!(rebased, ["Some(1)", "Some(1)", "Some(2)", "Some(3)"]);
    assert_eq!(stub.calls_holding("greengate ship").len(), 3);
}

/// `count` green PRs behind the base, in a world with a merge line.
fn behind(count: u64) -> (World, Stub, Vec<String>) {
    let world = World::new();
    world.line();
    let stub = stub();
    let branches = world.green(&stub, count);
    world.advance_main("m.txt", "m");
    (world, stub, branches)
}

fn in_flight(number: u64) -> Repository {
    let mut ledger = Repository::default();
    ledger.in_flight = Some(number);
    ledger
}

fn run_pass(world: &World, stub: &Stub, ledger: &mut Repository, branches: &[String]) -> Passed {
    let names: Vec<&str> = branches.iter().map(String::as_str).collect();
    pass(world, stub, ledger, &names)
}

#[test]
fn a_pr_in_flight_that_turns_red_or_is_gone_leaves_and_the_next_is_rebased() {
    for gone in [false, true] {
        let (world, mut stub, branches) = behind(2);
        stub.rollup = "FAILURE";
        let mut ledger = in_flight(if gone { 77 } else { 1 });
        if !gone {
            stub.checks.borrow_mut().insert(1, 10);
        }
        let passed = run_pass(&world, &stub, &mut ledger, &branches);
        // Gone: the oldest, `b1`, is taken.
        let next = if gone { 1 } else { 2 };
        assert_eq!(ledger.in_flight, Some(next), "{gone}");
        assert_eq!(passed.row(&format!("b{next}")).outcome, Outcome::Done);
        let left = if gone { "leave 77" } else { "leave 1" };
        assert_eq!(turns(&stub)[0], left);
    }
}

#[test]
fn an_unknown_answer_holds_every_other_rebase() {
    let (world, stub, branches) = behind(2);
    stub.prs.borrow_mut()[0]["mergeable"] = "UNKNOWN".into();
    let mut ledger = in_flight(1);
    let passed = run_pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(passed.row("b2").outcome, Outcome::Finishing(1));
    assert_eq!(lands(&stub), 0);
    assert_eq!(ledger.in_flight, Some(1));
}

#[test]
fn a_first_rebase_whose_land_fails_leaves_nothing_in_flight() {
    let (world, mut stub, branches) = behind(2);
    stub.refuse_land_of = Some("b1");
    let mut ledger = Repository::default();
    let passed = run_pass(&world, &stub, &mut ledger, &branches);
    assert!(matches!(passed.row("b1").outcome, Outcome::Failed(_)));
    assert_eq!(passed.row("b2").outcome, Outcome::Deferred);
    assert_eq!(ledger.in_flight, None);
    assert_eq!(turns(&stub), ["take 1", "leave 1"]);
}

#[test]
fn a_land_in_progress_is_stored_with_its_pr_and_its_rebase() {
    let (world, stub, branches) = behind(1);
    let old = world.on_origin("b1");
    let mut ledger = Repository::default();
    run_pass(&world, &stub, &mut ledger, &branches);
    let stored = stub.at_land.borrow();
    assert_eq!(stored[0].in_flight, Some(1));
    assert!(stored[0].replaced(&old), "recorded before the push");
    assert_eq!(turns(&stub), ["take 1", "take 1"], "taken, then renewed");
}

#[test]
fn checks_running_renew_the_turn_and_after_two_hours_the_next_is_taken() {
    for long in [false, true] {
        let (world, stub, branches) = behind(2);
        stub.checks.borrow_mut().insert(1, 75);
        let mut ledger = in_flight(1);
        if long {
            let head = world.on_origin("b1");
            let waiting = Judged {
                branch: "b1".into(),
                class: Class::Waiting(WaitFor::Checks),
                head,
                pr: Some(1),
            };
            ledger.replace_branches(vec![waiting], NOW - 3 * 60 * 60);
        }
        let passed = run_pass(&world, &stub, &mut ledger, &branches);
        if long {
            assert_eq!(ledger.in_flight, Some(2));
            assert_eq!(passed.row("b2").outcome, Outcome::Done);
            assert_eq!(turns(&stub)[0], "leave 1");
        } else {
            assert_eq!(ledger.in_flight, Some(1));
            assert_eq!(passed.row("b2").outcome, Outcome::Finishing(1));
            assert_eq!(turns(&stub), ["take 1"]);
        }
    }
}

#[test]
fn a_held_renewal_starts_the_wait_clock_again() {
    let (world, stub, branches) = behind(2);
    stub.checks.borrow_mut().insert(1, 75);
    let mut ledger = in_flight(1);
    ledger.queued_since = Some(NOW - 60 * 60);
    run_pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(ledger.in_flight, Some(1));
    assert_eq!(ledger.queued_since, None);
}

#[test]
fn a_renewal_another_worktree_holds_gives_the_pr_up_and_the_next_is_taken() {
    let (world, stub, branches) = behind(2);
    stub.checks.borrow_mut().insert(1, 75);
    stub.takes.borrow_mut().push_back(Ok(10));
    let mut ledger = in_flight(1);
    let passed = run_pass(&world, &stub, &mut ledger, &branches);
    assert!(matches!(passed.row("b1").outcome, Outcome::Refused(_)));
    assert_eq!(ledger.in_flight, Some(2));
    assert_eq!(passed.row("b2").outcome, Outcome::Done);
}

#[test]
fn a_ready_pr_waits_while_another_is_in_flight() {
    let world = World::new();
    world.line();
    let stub = stub();
    let branches = world.green(&stub, 2);
    stub.checks.borrow_mut().insert(1, 75);
    stub.takes.borrow_mut().push_back(Ok(75));
    let mut ledger = in_flight(1);
    let passed = run_pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(passed.row("b2").outcome, Outcome::Finishing(1));
    assert!(
        matches!(&passed.row("b1").outcome, Outcome::Queued(line) if line.contains("#9 holds")),
        "{:?}",
        passed.row("b1")
    );
    assert!(stub.calls_holding("greengate ship").is_empty());
}

#[test]
fn a_waiting_turn_rebases_nothing_until_it_is_held() {
    let (world, stub, branches) = behind(2);
    stub.takes.borrow_mut().push_back(Ok(75));
    let mut ledger = Repository::default();
    let first = run_pass(&world, &stub, &mut ledger, &branches);
    assert!(matches!(first.row("b1").outcome, Outcome::Queued(_)));
    assert_eq!(first.row("b2").outcome, Outcome::Finishing(1));
    assert_eq!((lands(&stub), ledger.in_flight), (0, Some(1)));
    let second = run_pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(second.row("b1").outcome, Outcome::Done);
    assert_eq!(lands(&stub), 1);
}

#[test]
fn another_worktrees_place_refuses_and_the_next_pr_is_tried() {
    let (world, stub, branches) = behind(2);
    stub.takes.borrow_mut().push_back(Ok(10));
    let mut ledger = Repository::default();
    let passed = run_pass(&world, &stub, &mut ledger, &branches);
    assert!(matches!(passed.row("b1").outcome, Outcome::Refused(_)));
    assert_eq!(passed.row("b2").outcome, Outcome::Done);
    assert_eq!(ledger.in_flight, Some(2));
}

#[test]
fn a_line_that_cannot_be_read_is_reported_and_passed_by() {
    let cases = [
        (Ok(1), "cannot fetch the ref", "git fetch origin"),
        (
            Err("timed out"),
            "timed out",
            "ls-remote origin refs/merge-turn/main",
        ),
    ];
    for (take, why, next) in cases {
        let (world, stub, branches) = behind(1);
        stub.takes.borrow_mut().extend([take, take]);
        let mut ledger = Repository::default();
        let passed = run_pass(&world, &stub, &mut ledger, &branches);
        assert_eq!(passed.row("b1").outcome, Outcome::Done);
        let unread = &passed.report.line_errors[0];
        assert!(unread.why.contains(why), "{unread:?}");
        assert!(unread.next.contains(next), "{unread:?}");
    }
}

#[test]
fn without_a_line_the_script_is_never_run() {
    for case in ["no ref", "off", "no script"] {
        let (world, stub, branches) = behind(1);
        match case {
            "no ref" => {
                sh(
                    &world.clone,
                    &["push", "-q", "origin", ":refs/merge-turn/main"],
                );
            }
            "off" => {
                sh(
                    &world.clone,
                    &["config", "greengate.ship.merge-turn", "off"],
                );
            }
            _ => std::fs::remove_file(world.root.join("merge_turn.py")).expect("remove"),
        }
        let mut ledger = Repository::default();
        let passed = run_pass(&world, &stub, &mut ledger, &branches);
        assert_eq!(passed.row("b1").outcome, Outcome::Done, "{case}");
        assert!(turns(&stub).is_empty(), "{case}");
        assert!(passed.report.line_errors.is_empty(), "{case}");
        assert_eq!(ledger.in_flight, Some(1), "the rule holds without a line");
    }
}

#[test]
fn ships_waits_keep_the_pr_in_flight_and_count_no_failure() {
    let pending = r#"{"status":"pending","detail":{"why":"waiting: #9 holds the turn"}}"#;
    let behind = r#"{"status":"behind","detail":{"why":"the head is behind main"}}"#;
    for (ship_exit, ship_json, why) in [(75, pending, "#9 holds"), (12, behind, "behind main")] {
        let world = World::new();
        let stub = Stub {
            ship_exit,
            ship_json,
            ..stub()
        };
        let branches = world.green(&stub, 2);
        let mut ledger = Repository::default();
        let passed = run_pass(&world, &stub, &mut ledger, &branches);
        let row = passed.row("b1");
        assert!(
            matches!(&row.outcome, Outcome::Queued(line) if line.contains(why)),
            "{row:?}"
        );
        assert_eq!(row.class, Class::Ready);
        assert_eq!(passed.row("b2").outcome, Outcome::Finishing(1));
        assert_eq!(ledger.in_flight, Some(1));
        assert_eq!(ledger.attempt(&row.head, NOW), Attempt::Clear);
    }
}

#[test]
fn a_blocked_ship_lets_the_next_pr_go_in_the_same_pass() {
    let world = World::new();
    world.line();
    let stub = Stub {
        ship_exit: 11,
        ..stub()
    };
    let branches = world.green(&stub, 2);
    let mut ledger = Repository::default();
    run_pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(
        stub.calls_holding("greengate ship"),
        [
            "greengate ship 1 --wait 0 --json",
            "greengate ship 2 --wait 0 --json"
        ]
    );
    assert_eq!(ledger.in_flight, None);
    assert_eq!(turns(&stub), ["leave 1", "leave 2"]);
}

#[test]
fn a_ship_that_wants_a_session_or_a_conflict_frees_the_place() {
    for conflict in [false, true] {
        let world = World::new();
        world.line();
        let stub = Stub {
            ship_exit: 1,
            ..stub()
        };
        let branches = world.green(&stub, 1);
        if conflict {
            world.advance_main("b1.txt", "other");
        }
        let mut ledger = in_flight(1);
        let passed = run_pass(&world, &stub, &mut ledger, &branches);
        assert!(matches!(passed.row("b1").outcome, Outcome::NeedsSession(_)));
        assert_eq!(ledger.in_flight, None, "{conflict}");
        assert_eq!(turns(&stub).last().expect("a call"), "leave 1");
    }
}

#[test]
fn a_base_that_moves_between_probe_and_merge_keeps_the_pr() {
    let world = World::new();
    let stub = stub();
    let branches = world.green(&stub, 1);
    let mut ledger = Repository::default();
    let found = probed(&world, &stub, &ledger, &["b1"]);
    world.advance_main("m.txt", "m");
    let passed = pass_with(&world, &stub, &mut ledger, found, &Setup::default());
    assert_eq!(
        passed.row("b1").outcome,
        Outcome::Queued("behind the base".into())
    );
    assert_eq!(ledger.in_flight, Some(1));
    let next = run_pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(next.row("b1").outcome, Outcome::Done);
    assert_eq!(lands(&stub), 1);
}

#[test]
fn a_dry_run_with_a_pr_in_flight_calls_no_script_and_writes_nothing() {
    let (world, stub, _branches) = behind(2);
    let mut ledger = in_flight(2);
    let found = probed(&world, &stub, &ledger, &["b1", "b2"]);
    let dry = Setup {
        options: Options {
            dry_run: true,
            ..LIVE
        },
        ..Setup::default()
    };
    let passed = pass_with(&world, &stub, &mut ledger, found, &dry);
    assert_eq!(passed.row("b2").outcome, Outcome::WouldDo);
    assert_eq!(passed.row("b1").outcome, Outcome::Finishing(2));
    assert_eq!(passed.persisted, 0);
    assert_eq!(ledger, in_flight(2));
    assert!(turns(&stub).is_empty());
}

#[test]
fn a_merge_that_never_comes_lets_the_next_pr_go_after_three_hours() {
    let world = World::new();
    let stub = Stub {
        ship_exit: 75,
        ..stub()
    };
    let branches = world.green(&stub, 2);
    let mut ledger = Repository::default();
    run_pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(ledger.queued_since, Some(NOW));
    ledger.queued_since = Some(NOW - 3 * 60 * 60);
    let passed = run_pass(&world, &stub, &mut ledger, &branches);
    let row = passed.row("b1");
    assert!(
        matches!(&row.outcome, Outcome::Failed(why) if why.contains("after 3 h")),
        "{row:?}"
    );
    assert!(matches!(row.class, Class::BackingOff(_)), "{row:?}");
    assert_eq!(ledger.in_flight, None);
    run_pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(ledger.in_flight, Some(2), "b1 backs off");
    assert_eq!(ledger.queued_since, Some(NOW), "its own wait");
}

#[test]
fn a_ready_pr_goes_before_an_older_one_that_needs_a_rebase() {
    let world = World::new();
    let stub = stub();
    let mut branches = world.green(&stub, 1);
    world.advance_main("m.txt", "m");
    let head = world.pushed("ready", "r.txt");
    world.review(&head);
    stub.prs.borrow_mut().push(pr(2, "ready", &head));
    branches.push("ready".into());
    let mut ledger = Repository::default();
    run_pass(&world, &stub, &mut ledger, &branches);
    let calls = stub.calls.borrow();
    let first = |mark: &str| calls.iter().position(|call| call.contains(mark));
    let (shipped, landed) = (first("greengate ship 2"), first("greengate land"));
    assert!(shipped.is_some() && shipped < landed, "{calls:?}");
}

#[test]
fn under_the_disk_floor_a_pr_that_needs_no_rebase_is_merged() {
    let world = World::new();
    let stub = stub();
    let mut branches = world.green(&stub, 1);
    world.advance_main("m.txt", "m");
    let head = world.pushed("ready", "r.txt");
    world.review(&head);
    stub.prs.borrow_mut().push(pr(2, "ready", &head));
    branches.push("ready".into());
    let mut ledger = in_flight(1);
    let names: Vec<&str> = branches.iter().map(String::as_str).collect();
    let found = probed(&world, &stub, &ledger, &names);
    let floor = Setup {
        options: Options {
            rebase_allowed: false,
            ..LIVE
        },
        ..Setup::default()
    };
    let passed = pass_with(&world, &stub, &mut ledger, found, &floor);
    assert_eq!(passed.row("b1").outcome, Outcome::Deferred);
    assert_eq!(passed.row("ready").outcome, Outcome::Done);
}

#[test]
fn a_busy_line_on_leaving_is_no_error() {
    let (world, mut stub, branches) = behind(1);
    stub.leave_exit = 75;
    let mut ledger = in_flight(77);
    let passed = run_pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(turns(&stub)[0], "leave 77");
    assert!(passed.report.line_errors.is_empty());
}

#[test]
fn a_push_of_another_branch_does_not_restart_the_wait_of_the_pr_in_flight() {
    let world = World::new();
    let stub = Stub {
        ship_exit: 75,
        ..stub()
    };
    let mut branches = world.green(&stub, 1);
    world.branch("new", "n.txt");
    branches.push("new".into());
    let mut ledger = in_flight(1);
    let since = NOW - 60 * 60;
    ledger.queued_since = Some(since);
    let passed = run_pass(&world, &stub, &mut ledger, &branches);
    assert_eq!(passed.row("new").outcome, Outcome::Done);
    assert_eq!(ledger.queued_since, Some(since));
}

#[test]
fn a_cut_read_of_the_merge_line_starts_no_rebase() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    world.review(&head);
    world.advance_main("b.txt", "b\n");
    std::fs::write(world.root.join("merge_turn.py"), "").expect("script");
    let stub = stub();
    stub.prs.borrow_mut().push(pr(5, "x", &head));
    let mut ledger = Repository::default();
    let found = probed(&world, &stub, &ledger, &["x"]);
    stub.cut
        .set(Some(("", "ls-remote origin refs/merge-turn/")));
    let passed = pass_with(&world, &stub, &mut ledger, found, &Setup::default());
    assert_eq!(passed.row("x").outcome, Outcome::Deferred);
    assert!(stub.calls_holding(" rebase ").is_empty());
    assert!(passed.report.line_errors.is_empty());
    assert_eq!(ledger.attempt(&head, NOW), Attempt::Clear);
    assert_eq!(ledger.in_flight, Some(5));
}

#[test]
fn a_cut_read_of_the_origin_url_defers_the_pull_request_step() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    let stub = stub();
    let mut ledger = Repository::default();
    let found = probed(&world, &stub, &ledger, &["x"]);
    stub.cut.set(Some(("", "remote get-url origin")));
    let passed = pass_with(&world, &stub, &mut ledger, found, &Setup::default());
    assert_eq!(passed.row("x").outcome, Outcome::Deferred);
    assert!(stub.calls_holding("gh pr create").is_empty());
    assert_eq!(ledger.attempt(&head, NOW), Attempt::Clear);
}

#[test]
fn a_proof_cut_after_a_land_writes_no_marker() {
    let world = World::new();
    let head = world.branch("prog/p/t1", "t.txt");
    let stub = stub();
    let mut ledger = Repository::default();
    let found = probed(&world, &stub, &ledger, &["prog/p/t1"]);
    stub.cut.set(Some((
        "greengate land --json",
        "ls-remote origin refs/heads/prog/p/t1",
    )));
    let passed = pass_with(&world, &stub, &mut ledger, found, &Setup::default());
    assert_eq!(passed.row("prog/p/t1").outcome, Outcome::Deferred);
    assert!(!stub.calls_holding("greengate land --json").is_empty());
    assert!(!marker_path(&world.root.join("markers"), "p", "t1").exists());
    assert_eq!(ledger.attempt(&head, NOW), Attempt::Clear);
}
