use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_core::test_support::{temp_dir, TempDir};

use super::*;
use crate::programme::reap::Real;
use crate::programme::stranded::board::parse_board;
use crate::programme::stranded::forge::GH_LIMIT;
use crate::programme::stranded::ledger::Rebased;
use crate::programme::stranded::{Checks, Fact, HoldReason, Step};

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
        let root = temp_dir("stranded-probe");
        let clone = root.join("widget");
        sh(&root, &["init", "--bare", "-b", "main", "origin.git"]);
        sh(&root, &["clone", "origin.git", "widget"]);
        sh(&clone, &["checkout", "-B", "main"]);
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
        sh(dir, &["commit", "-m", file]);
        sh(dir, &["rev-parse", "HEAD"])
    }

    /// A branch in its own worktree, cut from `origin/main`.
    fn branch(&self, name: &str) -> PathBuf {
        let path = self.root.join(format!("wt-{}", name.replace('/', "-")));
        let at = path.to_str().expect("utf8");
        sh(
            &self.clone,
            &[
                "worktree",
                "add",
                "--no-track",
                "-b",
                name,
                at,
                "origin/main",
            ],
        );
        path
    }

    /// A branch of one commit of `file`, pushed; its head.
    fn pushed(&self, name: &str, file: &str) -> String {
        let path = self.branch(name);
        let head = self.commit(&path, file, name);
        sh(&path, &["push", "origin", name]);
        head
    }
}

/// Real git, `sh` for the patch id; the forge and the tools are scripted.
#[derive(Default)]
struct Stub {
    remote: &'static str,
    gh_list: String,
    pages: Vec<String>,
    rollup: String,
    ci_exit: i32,
    ci_stderr: &'static str,
    /// `gh pr view` exits 1 saying this.
    view_error: Option<&'static str>,
    /// A signal ends the `gh pr view ... --json state` read.
    state_view_interrupted: bool,
    merged_state: &'static str,
    tree: String,
    calls: RefCell<Vec<String>>,
}

fn answer(code: i32, stdout: impl Into<String>) -> Result<Out, String> {
    Ok(Out {
        code,
        stdout: stdout.into(),
        stderr: String::new(),
    })
}

impl Runner for Stub {
    fn run(&self, program: &str, args: &[&str], cwd: &Path, wall: Duration) -> Result<Out, String> {
        self.calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        match program {
            "git" if args.ends_with(&["remote", "get-url", "origin"]) => answer(0, self.remote),
            "git" => {
                assert_eq!(args.first(), Some(&"--no-optional-locks"), "{args:?}");
                Real.run(program, args, cwd, wall)
            }
            "sh" => Real.run(program, args, cwd, wall),
            "gh" if args.starts_with(&["pr", "list"]) => answer(0, self.gh_list.clone()),
            "gh" if self.view_error.is_some() => Ok(Out {
                code: 1,
                stdout: String::new(),
                stderr: format!("{}\n", self.view_error.unwrap_or_default()),
            }),
            "gh" if args.ends_with(&["statusCheckRollup"]) => answer(0, self.rollup.clone()),
            "gh" => answer(0, format!(r#"{{"state":"{}"}}"#, self.merged_state)),
            "curl" => {
                let page = args
                    .last()
                    .and_then(|url| url.rsplit_once("&page="))
                    .and_then(|(_, page)| page.parse::<usize>().ok())
                    .expect("a list page");
                match self.pages.get(page - 1) {
                    Some(body) => answer(0, body.clone()),
                    None => answer(22, ""),
                }
            }
            "greengate" => Ok(Out {
                code: self.ci_exit,
                stdout: String::new(),
                stderr: self.ci_stderr.to_string(),
            }),
            "greenbelay" => answer(0, format!("{}\n", self.tree)),
            other => Err(format!("unexpected {other}")),
        }
    }

    fn read(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        wall: Duration,
    ) -> Result<Out, ReadFailure> {
        if self.state_view_interrupted
            && program == "gh"
            && args.starts_with(&["pr", "view"])
            && args.ends_with(&["--json", "state"])
        {
            return Err(ReadFailure::Interrupted);
        }
        self.run(program, args, cwd, wall)
            .map_err(ReadFailure::Failed)
    }
}

fn gh_pr(number: u64, state: &str, branch: &str, sha: &str, body: &str) -> serde_json::Value {
    serde_json::json!({
        "number": number, "state": state, "headRefName": branch, "headRefOid": sha,
        "isDraft": false, "mergeable": "MERGEABLE", "url": format!("u/{number}"),
        "body": body, "isCrossRepository": false, "baseRefName": "main",
    })
}

fn gh_list(prs: &[serde_json::Value]) -> String {
    serde_json::Value::from(prs.to_vec()).to_string()
}

fn stub() -> Stub {
    Stub {
        remote: GITHUB,
        gh_list: "[]".into(),
        tree: "a".repeat(64),
        ..Stub::default()
    }
}

/// Probes with each branch of `owners` given that board owner state.
fn run_with(world: &World, stub: &Stub, ledger: &Repository, owners: &[(&str, &str)]) -> Probed {
    run_closing(world, stub, (ledger, owners), &|_| None)
}

fn run_closing(
    world: &World,
    stub: &Stub,
    (ledger, owners): (&Repository, &[(&str, &str)]),
    cause_closed: &dyn Fn(&crate::programme::model::TicketRef) -> Option<bool>,
) -> Probed {
    let entries: Vec<serde_json::Value> = owners
        .iter()
        .map(|(branch, state)| {
            serde_json::json!({"path": null, "branch": branch, "sessions": [],
                "owner": {"state": state}, "pushed": null})
        })
        .collect();
    let board = serde_json::json!([{"path": world.clone, "worktrees": entries}]).to_string();
    let board = parse_board(&board, &world.clone).expect("board");
    let inputs = Inputs {
        repo_dir: &world.clone,
        board: &board,
        live_claim: &|_| Some(false),
        cause_closed,
        record: &|_| SessionRecord::Missing,
        ledger,
        review_dir: &world.root.join("by-tree"),
        netrc: &world.root.join("netrc"),
        pulls_dir: &world.root.join("pulls-cache"),
        say: &|_| {},
        now: NOW,
    };
    probe(stub, &inputs).expect("probe")
}

fn gone(world: &World, stub: &Stub, branches: &[&str]) -> Probed {
    let owners: Vec<(&str, &str)> = branches.iter().map(|b| (*b, "gone")).collect();
    run_with(world, stub, &Repository::default(), &owners)
}

fn of<'a>(probed: &'a Probed, name: &str) -> &'a Branch {
    probed
        .branches
        .iter()
        .find(|branch| branch.name == name)
        .expect("listed")
}

#[test]
fn unpushed_squash_merged_diverged_and_dirty_branches_are_told_apart() {
    let world = World::new();
    let local = world.commit(&world.branch("unpushed"), "u.txt", "u");

    // Two commits, squashed on main, the branch deleted on origin.
    let squashed = world.branch("squashed");
    world.commit(&squashed, "s1.txt", "1");
    world.commit(&squashed, "s2.txt", "2");
    sh(&squashed, &["push", "origin", "squashed"]);
    sh(&world.clone, &["merge", "--squash", "squashed"]);
    sh(&world.clone, &["commit", "-m", "squash"]);
    sh(&world.clone, &["push", "origin", "main", ":squashed"]);

    world.pushed("diverged", "d.txt");
    let diverged = world.root.join("wt-diverged");
    std::fs::write(diverged.join("d.txt"), "other").expect("write");
    sh(&diverged, &["commit", "-a", "--amend", "-m", "rewritten"]);

    world.pushed("dirty", "w.txt");
    std::fs::write(world.root.join("wt-dirty/new.txt"), "x").expect("write");

    let probed = gone(
        &world,
        &stub(),
        &["unpushed", "squashed", "diverged", "dirty"],
    );
    assert!(probed.forge_error.is_none(), "{:?}", probed.forge_error);
    assert_eq!(probed.branches.len(), 4, "the default branch is left out");

    let unpushed = of(&probed, "unpushed");
    assert_eq!(unpushed.class, Class::Unpushed);
    assert_eq!(unpushed.head, local);
    assert_eq!(unpushed.facts.origin, Some(Origin::Absent));

    let squashed = of(&probed, "squashed");
    assert_eq!(squashed.facts.unpushed, Some(false));
    assert_eq!(squashed.facts.in_base, Some(true));
    assert_eq!(squashed.class, Class::InBase);

    let diverged = of(&probed, "diverged");
    assert_eq!(diverged.facts.origin, Some(Origin::Diverged));
    assert_eq!(diverged.class, Class::UnpushedDiverged);

    let dirty = of(&probed, "dirty");
    assert_eq!(dirty.facts.uncommitted, Some(true));
    assert_eq!(dirty.class, Class::Held(HoldReason::Uncommitted));
}

#[test]
fn a_replaced_head_has_nothing_unpushed() {
    let world = World::new();
    let old = world.commit(&world.branch("moved"), "m.txt", "m");
    let mut ledger = Repository::default();
    ledger.record_rebase(Rebased {
        old_head: old,
        new_head: "n".into(),
        patch_id: "p".into(),
        old_reviewed: false,
    });
    let probed = run_with(&world, &stub(), &ledger, &[("moved", "gone")]);
    assert_eq!(of(&probed, "moved").facts.unpushed, Some(false));
}

#[test]
fn each_pr_state_is_read_and_a_forks_pr_is_not_the_branchs() {
    let world = World::new();
    let open = world.pushed("open", "o.txt");
    let merged = world.pushed("merged", "m.txt");
    let closed = world.pushed("closed", "c.txt");
    let mut fork = gh_pr(9, "OPEN", "closed", &closed, "");
    fork["isCrossRepository"] = true.into();
    let stub = Stub {
        gh_list: gh_list(&[
            gh_pr(1, "OPEN", "open", &open, "merge-after: other#7"),
            gh_pr(2, "MERGED", "merged", &merged, ""),
            gh_pr(3, "CLOSED", "closed", &closed, ""),
            fork,
        ]),
        merged_state: "MERGED",
        ..stub()
    };
    let probed = gone(&world, &stub, &["open", "merged", "closed"]);

    let open = of(&probed, "open");
    let pr = open.facts.prs.as_ref().and_then(|prs| prs.open.as_ref());
    let pr = pr.expect("open PR");
    assert_eq!(pr.checks, Some(Checks::Green));
    assert_eq!(pr.conflicting, Some(false));
    assert_eq!(pr.merge_after_merged, Some(true));
    assert_eq!(open.pr, Some((1, "u/1".into())));
    assert_eq!(open.class, Class::Unreviewed);
    assert!(stub
        .calls
        .borrow()
        .iter()
        .any(|call| call == "gh pr view 7 --repo acme/other --json state"));

    assert_eq!(of(&probed, "merged").class, Class::MergedWithMore);
    let closed = of(&probed, "closed");
    assert_eq!(closed.class, Class::ClosedUnmerged);
    assert!(closed.facts.prs.as_ref().expect("prs").open.is_none());
}

#[test]
fn a_cut_list_makes_the_branches_unknown() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    let prs: Vec<_> = (0..GH_LIMIT as u64)
        .map(|n| gh_pr(n, "CLOSED", "other", &head, ""))
        .collect();
    let stub = Stub {
        gh_list: gh_list(&prs),
        ..stub()
    };
    let probed = gone(&world, &stub, &["x"]);
    assert!(matches!(probed.forge_error, Some(ForgeError::Cut { .. })));
    assert_eq!(of(&probed, "x").class, Class::Unknown(Fact::PullRequests));
}

#[test]
fn only_cancelled_checks_are_cancelled() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    let class = |conclusions: &[&str]| {
        let checks: Vec<_> = conclusions
            .iter()
            .map(|c| serde_json::json!({"status": "COMPLETED", "conclusion": c}))
            .collect();
        let stub = Stub {
            gh_list: gh_list(&[gh_pr(1, "OPEN", "x", &head, "")]),
            ci_exit: 10,
            rollup: serde_json::json!({ "statusCheckRollup": checks }).to_string(),
            ..stub()
        };
        of(&gone(&world, &stub, &["x"]), "x").class.clone()
    };
    assert_eq!(class(&["SUCCESS", "CANCELLED"]), Class::CancelledChecks);
    assert_eq!(class(&["FAILURE", "CANCELLED"]), Class::RedChecks);
}

#[test]
fn a_stored_verdict_or_an_unchanged_rebase_is_a_review() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    let stub = Stub {
        gh_list: gh_list(&[gh_pr(1, "OPEN", "x", &head, "")]),
        ..stub()
    };
    let store = world.root.join("by-tree/widget");
    std::fs::create_dir_all(&store).expect("store");
    let verdict = store.join(format!("{}.json", stub.tree));

    let class = |ledger: &Repository| {
        let probed = run_with(&world, &stub, ledger, &[("x", "gone")]);
        of(&probed, "x").class.clone()
    };
    let empty = Repository::default();
    assert_eq!(class(&empty), Class::Unreviewed);
    std::fs::write(&verdict, r#"{"verdict":"block"}"#).expect("write");
    assert_eq!(class(&empty), Class::Unreviewed);
    std::fs::write(&verdict, r#"{"verdict":"approve-with-changes"}"#).expect("write");
    assert_eq!(class(&empty), Class::Ready);

    std::fs::remove_file(&verdict).expect("remove");
    let base = sh(&world.clone, &["rev-parse", "origin/main"]);
    let mut rebased = Repository::default();
    rebased.record_rebase(Rebased {
        old_head: "o".into(),
        new_head: head.clone(),
        patch_id: patch_id(&Real, &world.clone, &base, &head).expect("patch id"),
        old_reviewed: true,
    });
    assert_eq!(class(&rebased), Class::Ready);
}

#[test]
fn a_held_line_in_the_base_handoff_holds_the_ticket_branch() {
    let world = World::new();
    let ticket = "docs/programmes/p/t.md";
    let front = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"closed\"\n+++\n\n# T\n";
    world.commit(&world.clone, ticket, front);
    sh(&world.clone, &["push", "origin", "main"]);
    let path = world.branch("prog/p/t");
    world.commit(&path, "t.txt", "t");
    sh(&path, &["push", "origin", "prog/p/t"]);
    let held = format!("{front}\n## Handoff\n\n- held: wait for the person\n");
    world.commit(&world.clone, ticket, &held);
    sh(&world.clone, &["push", "origin", "main"]);

    let probed = gone(&world, &stub(), &["prog/p/t"]);
    let branch = of(&probed, "prog/p/t");
    assert_eq!(branch.facts.ticket_open, Some(false));
    assert_eq!(
        branch.class,
        Class::Held(HoldReason::Line("wait for the person".into()))
    );
}

#[test]
fn a_fold_branch_is_no_ticket_branch_and_a_base_only_ticket_is_read() {
    let world = World::new();
    world.pushed("prog/follow-ups/fold-x", "f.txt");
    world.pushed("prog/p/t", "t.txt");
    let front = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\n+++\n\n# T\n";
    let ticket = format!("{front}\n## Handoff\n\n- held: ask first\n");
    world.commit(&world.clone, "docs/programmes/p/t.md", &ticket);
    sh(&world.clone, &["push", "origin", "main"]);

    let probed = gone(&world, &stub(), &["prog/follow-ups/fold-x", "prog/p/t"]);
    let fold = of(&probed, "prog/follow-ups/fold-x");
    assert_eq!(fold.facts.ticket_open, Some(false));
    assert_eq!(fold.facts.handoff_held, Some(Vec::new()));
    assert_eq!(fold.class, Class::NoPr);
    let ticket = of(&probed, "prog/p/t");
    assert_eq!(ticket.facts.ticket_open, Some(true));
    assert_eq!(
        ticket.facts.handoff_held,
        Some(vec!["ask first".to_string()])
    );
}

#[test]
fn a_held_on_ticket_s_branch_is_held_like_a_held_line() {
    let world = World::new();
    world.pushed("prog/p/t", "t.txt");
    let front = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nheld_on = [\"other:p/t1\"]\n+++\n\n# T\n";
    world.commit(&world.clone, "docs/programmes/p/t.md", front);
    sh(&world.clone, &["push", "origin", "main"]);

    let probed = gone(&world, &stub(), &["prog/p/t"]);
    let ticket = of(&probed, "prog/p/t");
    assert_eq!(
        ticket.facts.handoff_held,
        Some(vec!["held on other:p/t1".to_string()])
    );
    assert!(matches!(ticket.class, Class::Held(_)), "{:?}", ticket.class);

    // Once its cause reads closed, nothing holds the branch.
    let probed = run_closing(
        &world,
        &stub(),
        (&Repository::default(), &[("prog/p/t", "gone")]),
        &|cause| Some(cause.label() == "other:p/t1"),
    );
    let ticket = of(&probed, "prog/p/t");
    assert_eq!(ticket.facts.handoff_held, Some(Vec::new()));
    assert!(
        !matches!(ticket.class, Class::Held(_)),
        "{:?}",
        ticket.class
    );
}

#[test]
fn a_forgejo_pr_git_can_merge_does_not_conflict() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    let pr = serde_json::json!({
        "number": 1, "state": "open", "merged": false, "draft": false,
        "title": "t", "mergeable": false, "html_url": "f/1", "body": null,
        "head": {"ref": "x", "label": "x", "sha": head, "repo_id": 1},
        "base": {"repo_id": 1},
    });
    let stub = Stub {
        remote: FORGEJO,
        pages: vec![serde_json::Value::from(vec![pr]).to_string()],
        ..stub()
    };
    let probed = gone(&world, &stub, &["x"]);
    let prs = of(&probed, "x").facts.prs.clone().expect("prs");
    assert_eq!(prs.open.expect("open").conflicting, Some(false));
}

#[test]
fn an_active_plan_and_both_names_of_a_rename_are_read() {
    let world = World::new();
    let path = world.branch("planned");
    world.commit(&path, "docs/plans/p.md", "---\nstatus: active\n---\n# P\n");
    sh(&path, &["mv", "a.txt", "b.txt"]);
    sh(&path, &["commit", "-m", "rename"]);
    sh(&path, &["push", "origin", "planned"]);
    let probed = gone(&world, &stub(), &["planned"]);
    let branch = of(&probed, "planned");
    assert_eq!(branch.facts.plan_active, Some(true));
    let changes = branch.facts.changes.as_ref().expect("changes");
    let renamed: Vec<&str> = changes
        .iter()
        .filter(|c| c.kind == ChangeKind::Renamed)
        .map(|c| c.path.as_str())
        .collect();
    assert_eq!(renamed, ["a.txt", "b.txt"]);
    assert_eq!(branch.class, Class::PlanActive);
}

#[test]
fn a_forgejo_list_is_read_over_two_pages_with_curl() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    let cert = ["config", "greengate.ship.client-cert", "/c/client.crt"];
    sh(&world.clone, &cert);
    let pr = |number: u64, branch: &str| {
        serde_json::json!({
            "number": number, "state": "open", "merged": false, "draft": false,
            "title": "t", "mergeable": true, "html_url": format!("f/{number}"), "body": null,
            "head": {"ref": branch, "label": branch, "sha": head, "repo_id": 1},
            "base": {"repo_id": 1},
        })
    };
    let first: Vec<_> = (100..150).map(|n| pr(n, "other")).collect();
    let stub = Stub {
        remote: FORGEJO,
        pages: vec![
            serde_json::Value::from(first).to_string(),
            serde_json::Value::from(vec![pr(1, "x")]).to_string(),
        ],
        ci_exit: 75,
        ..stub()
    };
    let probed = gone(&world, &stub, &["x"]);
    assert!(probed.forge_error.is_none(), "{:?}", probed.forge_error);
    assert_eq!(of(&probed, "x").pr, Some((1, "f/1".into())));
    let calls = stub.calls.borrow();
    let curls: Vec<&String> = calls.iter().filter(|c| c.starts_with("curl ")).collect();
    assert_eq!(curls.len(), 2, "{curls:?}");
    let expected = format!(
        "curl --fail --silent --show-error --max-time 30 --netrc-file {} --cert /c/client.crt ",
        world.root.join("netrc").display()
    );
    assert!(curls[0].starts_with(&expected), "{}", curls[0]);
    assert!(curls[1].ends_with(
        "https://git.example.org/api/v1/repos/acme/widget/pulls?state=all&limit=50&page=2"
    ));
    assert!(!calls.iter().any(|c| c.starts_with("gh ")));
}

#[test]
fn a_live_or_unknown_owner_runs_no_forge_command() {
    let world = World::new();
    world.pushed("live", "l.txt");
    world.commit(&world.branch("nobody"), "n.txt", "n");
    let stub = stub();
    let probed = run_with(&world, &stub, &Repository::default(), &[("live", "live")]);
    assert_eq!(of(&probed, "live").class, Class::LiveOwner);
    assert_eq!(of(&probed, "nobody").class, Class::UnknownOwner);
    for call in stub.calls.borrow().iter() {
        assert!(call.starts_with("git "), "{call}");
        assert!(!call.contains("get-url"), "{call}");
    }
}

#[test]
fn a_session_record_is_running_ended_missing_or_unreadable() {
    let dir = temp_dir("stranded-record");
    let id = "8bb6764f-151b-4253-babc-3bdc164677a0";
    let read = |alive: bool| session_record(&dir, id, |_| alive);
    assert_eq!(read(true), SessionRecord::Missing);
    let sessions = session_state::dir(&dir);
    std::fs::create_dir_all(&sessions).expect("dir");
    let file = sessions.join(format!("{id}.state"));
    let write = |text: &str| std::fs::write(&file, text).expect("write");
    write("not json\n");
    assert_eq!(read(true), SessionRecord::Unreadable);
    write("{\"at\":1,\"state\":\"working\",\"pid\":7}\n");
    assert_eq!(read(true), SessionRecord::Running);
    assert_eq!(read(false), SessionRecord::Ended);
    write("{\"at\":2,\"state\":\"ended\"}\n");
    assert_eq!(read(true), SessionRecord::Ended);
}

/// `small` changes one file; `big` holds that change and one more. The
/// listing has PR 1 for `small` and PR 2 for `big`, as `holder` edits it.
fn containment(holder: impl FnOnce(&mut serde_json::Value)) -> (World, Stub) {
    let world = World::new();
    let small = world.pushed("small", "s.txt");
    let path = world.branch("big");
    world.commit(&path, "s.txt", "small");
    let big = world.commit(&path, "b.txt", "b");
    sh(&path, &["push", "origin", "big"]);
    let mut second = gh_pr(2, "OPEN", "big", &big, "");
    holder(&mut second);
    let stub = Stub {
        gh_list: gh_list(&[gh_pr(1, "OPEN", "small", &small, ""), second]),
        ..stub()
    };
    (world, stub)
}

#[test]
fn a_pr_another_open_pr_holds_is_contained_until_that_one_merges() {
    let (world, stub) = containment(|_| {});
    let probed = gone(&world, &stub, &["small", "big"]);
    assert_eq!(of(&probed, "small").class, Class::Contained(2));
    assert_eq!(of(&probed, "small").class.step(), Step::Wait);
    assert_eq!(of(&probed, "big").facts.contained_in, None);

    sh(
        &world.clone,
        &["merge", "-q", "--no-ff", "origin/big", "-m", "m"],
    );
    sh(&world.clone, &["push", "-q", "origin", "main"]);
    let probed = gone(&world, &stub, &["small"]);
    assert_eq!(of(&probed, "small").class, Class::InBase);
}

#[test]
fn a_draft_held_forked_stacked_or_waiting_pr_contains_nothing() {
    type Edit = fn(&mut serde_json::Value);
    let cases: [(&str, Edit); 5] = [
        ("draft", |pr| pr["isDraft"] = true.into()),
        ("held", |pr| pr["body"] = "held: ask".into()),
        ("fork", |pr| pr["isCrossRepository"] = true.into()),
        ("stacked", |pr| pr["baseRefName"] = "small".into()),
        ("merge-after", |pr| pr["body"] = "merge-after: #1".into()),
    ];
    for (case, edit) in cases {
        let (world, mut stub) = containment(edit);
        stub.merged_state = "OPEN";
        let probed = gone(&world, &stub, &["small", "big"]);
        assert_eq!(of(&probed, "small").facts.contained_in, None, "{case}");
    }
}

#[test]
fn of_two_prs_with_the_same_patch_only_the_higher_is_contained() {
    let world = World::new();
    let low = world.pushed("low", "s.txt");
    let path = world.branch("high");
    let high = world.commit(&path, "s.txt", "low");
    sh(&path, &["push", "origin", "high"]);
    let stub = Stub {
        gh_list: gh_list(&[
            gh_pr(1, "OPEN", "low", &low, ""),
            gh_pr(2, "OPEN", "high", &high, ""),
        ]),
        ..stub()
    };
    let probed = gone(&world, &stub, &["low", "high"]);
    assert_eq!(of(&probed, "low").facts.contained_in, None);
    assert_eq!(of(&probed, "high").facts.contained_in, Some(1));
}

/// The causes filed under `branch`, as printed.
fn causes_of(probed: &Probed, branch: &str) -> Vec<String> {
    probed
        .causes
        .iter()
        .filter(|(name, _)| name == branch)
        .map(|(_, cause)| cause.to_string())
        .collect()
}

#[test]
fn a_ci_wait_or_pull_view_that_fails_keeps_the_class_and_says_why() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    let open = Stub {
        gh_list: gh_list(&[gh_pr(1, "OPEN", "x", &head, "")]),
        ..stub()
    };

    let stub = Stub {
        ci_exit: 2,
        ci_stderr: "first\nno such pull request\n",
        ..open
    };
    let probed = gone(&world, &stub, &["x"]);
    assert_eq!(of(&probed, "x").class, Class::Unknown(Fact::Checks));
    assert_eq!(
        causes_of(&probed, "x"),
        ["greengate ci wait: exit 2: no such pull request"]
    );

    let stub = Stub {
        ci_exit: 10,
        view_error: Some("rate limited"),
        ..stub
    };
    let probed = gone(&world, &stub, &["x"]);
    assert_eq!(of(&probed, "x").class, Class::Unknown(Fact::Checks));
    assert_eq!(
        causes_of(&probed, "x"),
        ["gh pr view: exit 1: rate limited"]
    );
}

#[test]
fn a_failed_merge_after_read_of_a_holder_names_both_pull_requests() {
    let (world, mut stub) = containment(|pr| pr["body"] = "merge-after: other#7".into());
    stub.view_error = Some("not found here");
    let probed = gone(&world, &stub, &["small"]);
    assert_eq!(of(&probed, "small").facts.contained_in, None);
    assert_eq!(
        causes_of(&probed, "small"),
        ["merge-after acme/other#7 of #2: gh pr view: exit 1: not found here"]
    );
}

#[test]
fn a_cut_merge_after_read_says_interrupted_alone() {
    let world = World::new();
    let head = world.pushed("x", "x.txt");
    let stub = Stub {
        gh_list: gh_list(&[gh_pr(1, "OPEN", "x", &head, "merge-after: other#7")]),
        state_view_interrupted: true,
        ..stub()
    };
    let probed = gone(&world, &stub, &["x"]);
    assert_eq!(causes_of(&probed, "x"), ["interrupted"]);
}
