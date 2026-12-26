//! `greenlift programme new-ticket` against a local bare-repo origin: the id a
//! ticket gets is held by a create-only ref, so no two runs share one, and an
//! origin that cannot be reached or refuses is reported with its own exit code.

use crate::common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};
use greenlift_programme::programme::ids::{draw_pair, generator};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\n+++\n# Demo programme

## Destination

Ship the demo.

## Notes

Nothing yet.

## Decisions so far

Nothing yet.

## Not yet specified

Nothing yet.

## Out of scope

Nothing yet.
";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_command(dir)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "core.hooksPath=/dev/null",
            // A machine's `init.templateDir` would copy its real hooks
            // into every repository the test makes.
            "-c",
            "init.templateDir=",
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
    String::from_utf8_lossy(&out.stdout).into_owned()
}

struct World {
    _scratch: TempDir,
    root: PathBuf,
    origin: PathBuf,
}

impl World {
    fn new(tag: &str, map: &str) -> Self {
        let scratch = short_temp_dir(&format!("ids-{tag}"));
        let root = scratch.to_path_buf();
        let origin = root.join("origin.git");
        std::fs::create_dir_all(&origin).expect("origin dir");
        git(&origin, &["init", "-q", "--bare"]);
        let repo = root.join("alpha");
        std::fs::create_dir_all(repo.join("docs/programmes/demo")).expect("programme dir");
        git(&repo, &["init", "-q"]);
        std::fs::write(repo.join("docs/programmes/demo/map.md"), map).expect("map");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        git(
            &repo,
            &["remote", "add", "origin", origin.to_str().expect("utf8")],
        );
        Self {
            _scratch: scratch,
            root,
            origin,
        }
    }

    fn repo(&self) -> PathBuf {
        self.root.join("alpha")
    }

    fn tickets(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.repo().join("docs/programmes/demo"))
            .expect("programme dir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|name| name != "map.md")
            .collect();
        names.sort();
        names
    }

    fn new_ticket(&self, seed: &str, extra: &[&str]) -> Output {
        self.new_ticket_with(seed, extra, &[])
    }

    fn new_ticket_with(&self, seed: &str, extra: &[&str], env: &[(&str, &str)]) -> Output {
        let mut command = common::greenlift(BIN);
        command
            .env("GREENLIFT_STATE_DIR", self.root.join("state"))
            .env("GREENLIFT_ID_SEED", seed)
            .env("GREENLIFT_SESSION_ID", "test-session")
            // The pushes greenlift makes read no global or system git
            // config: no hooks path, template or credential helper of
            // the machine running the test.
            .env("GIT_CONFIG_GLOBAL", self.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["programme", "new-ticket", "demo", "--dir"])
            .arg(self.repo())
            .args(extra);
        for (name, setting) in env {
            command.env(name, setting);
        }
        command.output().expect("greenlift runs")
    }

    fn reserved_refs(&self) -> Vec<String> {
        git(
            &self.origin,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/programmes/ids/",
            ],
        )
        .lines()
        .map(str::to_string)
        .collect()
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn pair_of(out: &Output) -> String {
    text(&out.stdout)
        .split('\t')
        .next()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn a_ticket_is_written_under_a_reserved_pair_and_check_accepts_it() {
    let world = World::new("write", MAP);
    let first = world.new_ticket("6", &["--name", "Earlier"]);
    assert_eq!(first.status.code(), Some(0), "{}", text(&first.stderr));
    let earlier = format!("{}-earlier", pair_of(&first));
    let out = world.new_ticket(
        "7",
        &["--name", "Fix the bump queue", "--blocked-by", &earlier],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let pair = pair_of(&out);
    let stdout = text(&out.stdout);
    let (_, path) = stdout.trim_end().split_once('\t').expect("pair and path");
    assert!(
        path.ends_with(&format!("{pair}-fix-the-bump-queue.md")),
        "{path}"
    );
    let file = std::fs::read_to_string(path).expect("ticket file");
    assert!(file.starts_with(&format!(
        "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = [\"{earlier}\"]\n"
    )));
    assert!(
        file.contains("# Fix the bump queue\n\n## Question\n"),
        "{file}"
    );
    assert!(text(&out.stderr)
        .trim_end()
        .ends_with("new-ticket slug=demo tries=1 outcome=ok"));
    assert!(world
        .reserved_refs()
        .contains(&format!("refs/programmes/ids/demo/{pair}")));
    let message = git(
        &world.origin,
        &[
            "log",
            "-1",
            "--format=%B",
            &format!("refs/programmes/ids/demo/{pair}"),
        ],
    );
    for part in [
        "slug: demo",
        &format!("stem: {pair}-fix-the-bump-queue"),
        "name: Fix the bump queue",
        "session: test-session",
        "nonce: ",
    ] {
        assert!(message.contains(part), "{part} in {message}");
    }
    let check = common::greenlift(BIN)
        .env("GREENLIFT_STATE_DIR", world.root.join("state"))
        .args(["programme", "check", "--no-fetch"])
        .arg(world.repo().join("docs/programmes/demo"))
        .output()
        .expect("check runs");
    assert_eq!(check.status.code(), Some(0), "{}", text(&check.stderr));
}

#[test]
fn the_same_seed_never_hands_out_an_id_whose_ref_exists() {
    let world = World::new("again", MAP);
    let first = world.new_ticket("5", &["--name", "One"]);
    assert_eq!(first.status.code(), Some(0), "{}", text(&first.stderr));
    let second = world.new_ticket("5", &["--name", "Two"]);
    assert_eq!(second.status.code(), Some(0), "{}", text(&second.stderr));
    assert_ne!(pair_of(&first), pair_of(&second));
    assert!(
        text(&second.stderr).contains("tries=2 outcome=ok"),
        "{}",
        text(&second.stderr)
    );
    assert_eq!(world.reserved_refs().len(), 2);
    assert_eq!(world.tickets().len(), 2);
}

#[test]
fn two_concurrent_runs_with_one_seed_get_different_ids() {
    let world = World::new("race", MAP);
    let (first, second) = std::thread::scope(|scope| {
        let alpha_run = scope.spawn(|| world.new_ticket("11", &["--name", "Alpha"]));
        let beta_run = scope.spawn(|| world.new_ticket("11", &["--name", "Beta"]));
        (
            alpha_run.join().expect("alpha"),
            beta_run.join().expect("beta"),
        )
    });
    assert_eq!(first.status.code(), Some(0), "{}", text(&first.stderr));
    assert_eq!(second.status.code(), Some(0), "{}", text(&second.stderr));
    assert_ne!(pair_of(&first), pair_of(&second));
    assert_eq!(world.reserved_refs().len(), 2);
}

#[test]
fn an_unreachable_origin_exits_23_and_writes_nothing() {
    let world = World::new("down", MAP);
    git(
        &world.repo(),
        &["remote", "set-url", "origin", "/nonexistent/origin.git"],
    );
    let out = world.new_ticket("3", &["--name", "Lost"]);
    assert_eq!(out.status.code(), Some(23), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    assert!(world.tickets().is_empty());
    let stderr = text(&out.stderr);
    assert!(stderr.contains("new-ticket demo: Lost"), "{stderr}");
    assert!(stderr
        .trim_end()
        .ends_with("new-ticket slug=demo tries=1 outcome=unreachable"));
}

#[test]
fn an_origin_that_refuses_everything_exits_1_after_one_try() {
    let world = World::new("refuse", MAP);
    let hook = world.origin.join("hooks/pre-receive");
    std::fs::create_dir_all(hook.parent().expect("hooks")).expect("hooks dir");
    std::fs::write(&hook, "#!/bin/sh\necho no >&2\nexit 1\n").expect("hook");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let out = world.new_ticket("3", &["--name", "Refused"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    assert!(world.tickets().is_empty());
    assert!(text(&out.stderr)
        .trim_end()
        .ends_with("new-ticket slug=demo tries=1 outcome=refused"));
}

#[test]
fn a_map_that_is_not_open_for_work_exits_8() {
    for status in ["proposed", "abandoned", "done"] {
        let map = MAP.replace("\"approved\"", &format!("\"{status}\""));
        let world = World::new(&format!("map-{status}"), &map);
        let out = world.new_ticket("3", &["--name", "Late"]);
        assert_eq!(
            out.status.code(),
            Some(8),
            "{status}: {}",
            text(&out.stderr)
        );
        assert!(world.reserved_refs().is_empty());
        assert!(world.tickets().is_empty());
    }
}

#[test]
fn the_remote_comes_from_the_flag_then_the_environment() {
    let world = World::new("remote", MAP);
    git(
        &world.repo(),
        &[
            "remote",
            "add",
            "forge",
            world.origin.to_str().expect("utf8"),
        ],
    );
    git(
        &world.repo(),
        &["remote", "set-url", "origin", "/nonexistent/origin.git"],
    );
    let flag = world.new_ticket("1", &["--name", "By flag", "--remote", "forge"]);
    assert_eq!(flag.status.code(), Some(0), "{}", text(&flag.stderr));
    let env = world.new_ticket_with("2", &["--name", "By env"], &[("GREENLIFT_REMOTE", "forge")]);
    assert_eq!(env.status.code(), Some(0), "{}", text(&env.stderr));
}

const TICKET: &str = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = []\nrepos = [\"alpha\"]\n+++\n# A ticket\n\n## Question\n\n";

impl World {
    fn greenlift(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut command = common::greenlift(BIN);
        command
            .env("GREENLIFT_STATE_DIR", self.root.join("state"))
            .env("GREENLIFT_SESSION_ID", "test-session")
            .env("GIT_CONFIG_GLOBAL", self.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["programme"])
            .args(args);
        for (name, setting) in env {
            command.env(name, setting);
        }
        command.output().expect("greenlift runs")
    }

    fn programme_dir(&self) -> PathBuf {
        self.repo().join("docs/programmes/demo")
    }

    fn check(&self, extra: &[&str]) -> Output {
        let dir = self.programme_dir();
        let mut args = vec!["check"];
        args.extend_from_slice(extra);
        args.push(dir.to_str().expect("utf8"));
        self.greenlift(&args, &[])
    }

    fn write_ticket(&self, stem: &str) {
        std::fs::write(self.programme_dir().join(format!("{stem}.md")), TICKET).expect("ticket");
    }

    /// A reservation ref as `new-ticket` would leave it, with `date`.
    fn reserve_by_hand(&self, pair: &str, stem: &str, date: &str) {
        let repo = self.repo();
        let tree = git(&repo, &["mktree"]);
        let message = format!(
            "reserve {stem}\n\nslug: demo\nstem: {stem}\nname: By hand\nsession: hand\ndate: {date}\nnonce: 0000000000000001\n"
        );
        let commit = git(&repo, &["commit-tree", tree.trim(), "-m", &message]);
        git(
            &repo,
            &[
                "push",
                "origin",
                &format!("{}:refs/programmes/ids/demo/{pair}", commit.trim()),
            ],
        );
    }

    fn commit_all(&self, message: &str) {
        git(&self.repo(), &["add", "."]);
        git(&self.repo(), &["commit", "-q", "-m", message]);
    }

    fn push_main(&self) {
        git(
            &self.repo(),
            &["push", "-q", "origin", "HEAD:refs/heads/main"],
        );
        git(&self.repo(), &["fetch", "-q", "origin"]);
    }
}

fn stem_of(out: &Output) -> String {
    let stdout = text(&out.stdout);
    let (_, path) = stdout.trim_end().split_once('\t').expect("pair and path");
    Path::new(path)
        .file_stem()
        .expect("stem")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn a_bare_pair_names_the_ticket_in_claim_and_release_and_an_unknown_pair_exits_24() {
    let world = World::new("resolve", MAP);
    let made = world.new_ticket("21", &["--name", "Resolve me"]);
    assert_eq!(made.status.code(), Some(0), "{}", text(&made.stderr));
    let (pair, stem) = (pair_of(&made), stem_of(&made));
    let dir = world.repo();
    let dir = dir.to_str().expect("utf8");
    let drive = [("GREENLIFT_DRIVE_PASS", "1")];
    let by_pair = world.greenlift(
        &["claim", "demo", &pair, "--dir", dir, "--session", "s1"],
        &drive,
    );
    assert_eq!(by_pair.status.code(), Some(0), "{}", text(&by_pair.stderr));
    assert!(
        text(&by_pair.stderr).contains(&stem),
        "{}",
        text(&by_pair.stderr)
    );
    let released = world.greenlift(
        &["release", "demo", &pair, "--dir", dir, "--session", "s1"],
        &[],
    );
    assert_eq!(
        released.status.code(),
        Some(0),
        "{}",
        text(&released.stderr)
    );
    assert!(text(&released.stderr).contains(&stem));
    let by_stem = world.greenlift(
        &["claim", "demo", &stem, "--dir", dir, "--session", "s1"],
        &drive,
    );
    assert_eq!(by_stem.status.code(), Some(0), "{}", text(&by_stem.stderr));
    let unknown = world.greenlift(
        &[
            "claim",
            "demo",
            "bold-otter",
            "--dir",
            dir,
            "--session",
            "s1",
        ],
        &drive,
    );
    assert_eq!(unknown.status.code(), Some(24), "{}", text(&unknown.stderr));
    assert!(text(&unknown.stderr)
        .contains("no ticket bold-otter in demo; list them with: greenlift programme ids demo"));
    let wait = world.greenlift(&["wait", "demo", "bold-otter", "--dir", dir], &[]);
    assert_eq!(wait.status.code(), Some(24));
    let launch = world.greenlift(
        &[
            "launch",
            "demo",
            "bold-otter",
            "--dir",
            dir,
            "--driver",
            "s1",
        ],
        &[],
    );
    assert_eq!(launch.status.code(), Some(24), "{}", text(&launch.stderr));
}

#[test]
fn a_pair_that_starts_two_files_lists_each_stem_and_exits_24() {
    let world = World::new("ambiguous", MAP);
    world.write_ticket("amber-otter-one");
    world.write_ticket("amber-otter-two");
    let dir = world.repo();
    let out = world.greenlift(
        &[
            "release",
            "demo",
            "amber-otter",
            "--dir",
            dir.to_str().expect("utf8"),
            "--session",
            "s",
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(24), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        stderr.lines().any(|line| line == "amber-otter-one"),
        "{stderr}"
    );
    assert!(
        stderr.lines().any(|line| line == "amber-otter-two"),
        "{stderr}"
    );
}

#[test]
fn new_ticket_blocked_by_takes_a_bare_pair_and_stores_the_full_stem() {
    let world = World::new("blocked", MAP);
    let first = world.new_ticket("31", &["--name", "First"]);
    let stem = stem_of(&first);
    let second = world.new_ticket(
        "32",
        &["--name", "Second", "--blocked-by", &pair_of(&first)],
    );
    assert_eq!(second.status.code(), Some(0), "{}", text(&second.stderr));
    let file = std::fs::read_to_string(
        text(&second.stdout)
            .trim_end()
            .split_once('\t')
            .expect("path")
            .1,
    )
    .expect("file");
    assert!(
        file.contains(&format!("blocked_by = [\"{stem}\"]")),
        "{file}"
    );
    let unknown = world.new_ticket("33", &["--name", "Third", "--blocked-by", "bold-otter"]);
    assert_eq!(unknown.status.code(), Some(24), "{}", text(&unknown.stderr));
    assert_eq!(world.reserved_refs().len(), 2);
}

#[test]
fn rename_ticket_moves_the_file_and_rewrites_what_names_it() {
    let world = World::new("rename", MAP);
    let first = world.new_ticket("41", &["--name", "Old name"]);
    let old = stem_of(&first);
    let second = world.new_ticket("42", &["--name", "Waits", "--blocked-by", &old]);
    let waiting = stem_of(&second);
    let map_path = world.programme_dir().join("map.md");
    let map = std::fs::read_to_string(&map_path).expect("map");
    std::fs::write(&map_path, format!("{map}\nSee {old} first.\n")).expect("map");
    std::fs::create_dir_all(world.repo().join("docs/plans")).expect("plans");
    let plan = world.repo().join("docs/plans/p.md");
    std::fs::write(
        &plan,
        format!("---\nticket: alpha:demo/{old}\n---\n# Plan\n"),
    )
    .expect("plan");
    world.commit_all("tickets");
    git(&world.repo(), &["branch", &format!("prog/demo/{old}")]);
    let dir = world.repo();
    let out = world.greenlift(
        &[
            "rename-ticket",
            "demo",
            &pair_of(&first),
            "--dir",
            dir.to_str().expect("utf8"),
        ],
        &[("GREENLIFT_ID_SEED", "43")],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    let (printed_old, new) = stdout.trim_end().split_once('\t').expect("old and new");
    assert_eq!(printed_old, old);
    assert!(new.ends_with("-old-name"), "{new}");
    assert_ne!(new, old);
    let files = world.tickets();
    assert!(
        files.contains(&format!("{new}.md")) && !files.contains(&format!("{old}.md")),
        "{files:?}"
    );
    let waits = std::fs::read_to_string(world.programme_dir().join(format!("{waiting}.md")))
        .expect("waits");
    assert!(
        waits.contains(&format!("\"{new}\"")) && !waits.contains(&old),
        "{waits}"
    );
    let map = std::fs::read_to_string(&map_path).expect("map");
    assert!(map.contains(&format!("See {new} first.")), "{map}");
    let plan_text = std::fs::read_to_string(&plan).expect("plan");
    assert!(
        plan_text.contains(&format!("ticket: alpha:demo/{new}\n")),
        "{plan_text}"
    );
    let stderr = text(&out.stderr);
    for part in [
        format!("git push origin prog/demo/{new}"),
        "gh pr close".to_string(),
        "closes its open pull request".to_string(),
    ] {
        assert!(stderr.contains(&part), "{part} in {stderr}");
    }
    assert!(world
        .reserved_refs()
        .iter()
        .any(|name| name.ends_with(new.split("-old-name").next().expect("pair"))));
    // The repaired plan, committed on the new programme branch, names the new key.
    git(
        &world.repo(),
        &["checkout", "-q", "-b", &format!("prog/demo/{new}")],
    );
    world.commit_all("rename");
    let gate = greenlift_programme::programme::gitgate::Gate::for_open_files();
    let key = format!("alpha:demo/{new}");
    assert_eq!(
        greenlift_programme::programme::load::branch_plan(&gate, &world.repo(), "demo", new, &key)
            .expect("plan holder"),
        greenlift_programme::programme::load::BranchPlan::Named
    );
}

#[test]
fn rename_ticket_of_an_unknown_pair_exits_24_and_reserves_nothing() {
    let world = World::new("rename-none", MAP);
    let dir = world.repo();
    let out = world.greenlift(
        &[
            "rename-ticket",
            "demo",
            "bold-otter",
            "--dir",
            dir.to_str().expect("utf8"),
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(24), "{}", text(&out.stderr));
    assert!(world.reserved_refs().is_empty());
}

fn ids_of(world: &World, extra: &[&str]) -> Output {
    let dir = world.repo();
    let mut args = vec!["ids", "demo", "--dir", dir.to_str().expect("utf8")];
    args.extend_from_slice(extra);
    world.greenlift(&args, &[])
}

#[test]
fn ids_lists_each_reservation_with_its_state() {
    let world = World::new("ids", MAP);
    let main_ticket = world.new_ticket("51", &["--name", "On main"]);
    world.commit_all("main ticket");
    world.push_main();
    git(&world.repo(), &["checkout", "-q", "-b", "feature"]);
    let branch_ticket = world.new_ticket("52", &["--name", "On branch"]);
    world.commit_all("branch ticket");
    git(&world.repo(), &["push", "-q", "origin", "feature"]);
    let loose = world.new_ticket("53", &["--name", "Loose"]);
    world.reserve_by_hand("amber-otter", "amber-otter-old", "2020-01-01");
    let out = ids_of(&world, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    let rows: Vec<Vec<&str>> = stdout
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(rows.len(), 4, "{stdout}");
    let state_of = |pair: &str| {
        rows.iter()
            .find(|row| row[0] == pair)
            .map(|row| (row[1], row[3], row[4]))
            .expect("row")
    };
    assert_eq!(state_of(&pair_of(&main_ticket)).2, "on main");
    assert_eq!(state_of(&pair_of(&branch_ticket)).2, "on branch feature");
    assert_eq!(state_of(&pair_of(&loose)).2, "reserved");
    let old = state_of("amber-otter");
    assert_eq!(
        (old.0, old.1, old.2),
        ("amber-otter-old", "hand", "expired")
    );
    let nul = ids_of(&world, &["-z"]);
    assert_eq!(
        text(&nul.stdout)
            .split('\0')
            .filter(|record| !record.is_empty())
            .count(),
        4
    );
    assert!(!text(&nul.stdout).contains('\n'));
    let json = ids_of(&world, &["--json"]);
    let records: serde_json::Value = serde_json::from_slice(&json.stdout).expect("json");
    assert_eq!(records.as_array().expect("array").len(), 4);
    assert_eq!(records[0]["pair"], "amber-otter");
    assert_eq!(records[0]["state"], "expired");
}

#[test]
fn ids_exits_23_when_the_remote_cannot_be_read() {
    let world = World::new("ids-down", MAP);
    git(
        &world.repo(),
        &["remote", "set-url", "origin", "/nonexistent/origin.git"],
    );
    let out = ids_of(&world, &[]);
    assert_eq!(out.status.code(), Some(23), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
}

const UNVERIFIED: &str = "unverified: id refs not fetched; run git fetch origin '+refs/programmes/ids/*:refs/programmes/ids/*'";

#[test]
fn check_without_the_refs_says_unverified_once_and_exits_0() {
    let world = World::new("unverified", MAP);
    world.write_ticket("amber-otter-first");
    world.write_ticket("bold-fox-second");
    let out = world.check(&["--no-fetch"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stderr).matches(UNVERIFIED).count(),
        1,
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn check_warns_about_a_word_id_nobody_allocated_and_still_exits_0() {
    let world = World::new("never", MAP);
    world.write_ticket("amber-otter-first");
    let out = world.check(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("amber-otter-first.md:1:"), "{stderr}");
    assert!(
        stderr.contains("id amber-otter was never allocated"),
        "{stderr}"
    );
    assert!(!stderr.contains("unverified"), "{stderr}");
}

#[test]
fn check_reports_a_hand_renamed_word_id_with_both_stems() {
    let world = World::new("renamed", MAP);
    let made = world.new_ticket("61", &["--name", "Original"]);
    let (pair, stem) = (pair_of(&made), stem_of(&made));
    let dir = world.programme_dir();
    std::fs::rename(
        dir.join(format!("{stem}.md")),
        dir.join(format!("{pair}-by-hand.md")),
    )
    .expect("rename");
    let out = world.check(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains(&format!("id {pair} was never allocated for {pair}-by-hand")),
        "{stderr}"
    );
    assert!(stderr.contains(&stem), "{stderr}");
}

#[test]
fn two_pr_trees_reusing_one_pair_are_told_apart_by_their_stems() {
    let world = World::new("two-trees", MAP);
    let made = world.new_ticket("71", &["--name", "Mine"]);
    let (pair, stem) = (pair_of(&made), stem_of(&made));
    world.commit_all("base");
    for (branch, name) in [
        ("tree-a", stem.clone()),
        ("tree-b", format!("{pair}-copied")),
    ] {
        let tree = world.root.join(branch);
        git(
            &world.repo(),
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                branch,
                tree.to_str().expect("utf8"),
            ],
        );
        let programme = tree.join("docs/programmes/demo");
        std::fs::remove_file(programme.join(format!("{stem}.md"))).expect("remove the base ticket");
        std::fs::write(programme.join(format!("{name}.md")), TICKET).expect("ticket");
        let out = common::greenlift(BIN)
            .env("GREENLIFT_STATE_DIR", world.root.join("state"))
            .env("GIT_CONFIG_GLOBAL", world.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["programme", "check"])
            .arg(&programme)
            .output()
            .expect("check runs");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let stderr = text(&out.stderr);
        let reported = stderr.contains(&format!("id {pair} was never allocated for {pair}-copied"));
        assert_eq!(reported, branch == "tree-b", "{branch}: {stderr}");
    }
    // The first PR's ticket is now on the comparison ref; the second PR,
    // still reusing the pair under another stem, is told apart all the same.
    world.push_main();
    let programme = world.root.join("tree-b/docs/programmes/demo");
    let out = common::greenlift(BIN)
        .env("GREENLIFT_STATE_DIR", world.root.join("state"))
        .env("GIT_CONFIG_GLOBAL", world.root.join("gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "programme",
            "check",
            "--no-fetch",
            "--with-ref",
            "origin/main",
        ])
        .arg(&programme)
        .output()
        .expect("check runs");
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains(&format!("id {pair} was never allocated for {pair}-copied")),
        "{stderr}"
    );
}

#[test]
fn check_with_a_ref_reports_added_numbered_and_unlisted_stems_and_not_legacy_ones() {
    let world = World::new("with-ref", MAP);
    world.write_ticket("f9-legacy");
    world.commit_all("legacy");
    world.push_main();
    git(&world.repo(), &["checkout", "-q", "-b", "feature"]);
    world.write_ticket("f10-new");
    world.write_ticket("custom-ticket");
    let out = world.check(&["--no-fetch", "--with-ref", "origin/main"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("numbered id f10 added after the allocator; rename it with greenlift programme rename-ticket demo f10-new"),
        "{stderr}"
    );
    assert!(
        stderr.contains("id custom-ticket was never allocated"),
        "{stderr}"
    );
    assert!(!stderr.contains("f9-legacy.md:1:"), "{stderr}");
}

#[test]
fn a_due_that_is_not_a_real_date_and_a_name_with_a_control_character_exit_2() {
    let world = World::new("validate", MAP);
    for due in ["2026-02-30", "2026-1-5", "tomorrow", "2026-13-01"] {
        let out = world.new_ticket("5", &["--name", "Dated", "--due", due]);
        assert_eq!(out.status.code(), Some(2), "{due}: {}", text(&out.stderr));
    }
    for name in ["Two\nlines", "Tab\there", "Bell\u{7}"] {
        let out = world.new_ticket("5", &["--name", name]);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{name:?}: {}",
            text(&out.stderr)
        );
    }
    assert!(world.reserved_refs().is_empty());
    assert!(world.tickets().is_empty());
}

#[test]
fn a_signal_after_the_reservation_still_writes_the_ticket_and_exits_130_or_143() {
    for (signal, code) in [("INT", 130), ("TERM", 143)] {
        let world = World::new(&format!("signal-{signal}"), MAP);
        let out = world.new_ticket_with(
            "9",
            &["--name", "Interrupted"],
            &[("GREENLIFT_TEST_INTERRUPT_AFTER_RESERVE", signal)],
        );
        assert_eq!(out.status.code(), Some(code), "{}", text(&out.stderr));
        let tickets = world.tickets();
        assert_eq!(tickets.len(), 1, "{tickets:?}");
        let refs = world.reserved_refs();
        assert_eq!(refs.len(), 1, "{refs:?}");
        let pair = refs[0].rsplit('/').next().expect("pair");
        let stderr = text(&out.stderr);
        assert!(
            stderr.contains(&format!("greenlift: interrupted; reserved {pair}: ")),
            "{stderr}"
        );
        assert!(stderr.contains(&tickets[0]), "{stderr}");
    }
}

#[test]
fn a_closed_map_names_the_follow_ups_command_with_the_name() {
    let map = MAP.replace("\"approved\"", "\"done\"");
    let world = World::new("closed-hint", &map);
    let out = world.new_ticket("3", &["--name", "Late work"]);
    assert_eq!(out.status.code(), Some(8));
    assert!(
        text(&out.stderr)
            .contains("greenlift programme new-ticket follow-ups --name \"Late work\""),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn claim_release_and_rename_ticket_each_exit_24_for_an_unknown_pair() {
    let world = World::new("unknown-24", MAP);
    let dir = world.repo();
    let dir = dir.to_str().expect("utf8");
    let drive = [("GREENLIFT_DRIVE_PASS", "1")];
    for args in [
        vec![
            "claim",
            "demo",
            "bold-otter",
            "--dir",
            dir,
            "--session",
            "s1",
        ],
        vec![
            "release",
            "demo",
            "bold-otter",
            "--dir",
            dir,
            "--session",
            "s1",
        ],
        vec!["rename-ticket", "demo", "bold-otter", "--dir", dir],
    ] {
        let out = world.greenlift(&args, &drive);
        assert_eq!(
            out.status.code(),
            Some(24),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
}

/// `scripts/check-programmes.sh`, the CI gate, run on a world: it greps the
/// check's warning text, so this pins the messages it depends on.
fn gate(world: &World) -> Output {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/check-programmes.sh");
    let scripts = world.repo().join("scripts");
    std::fs::create_dir_all(&scripts).expect("scripts dir");
    let copy = scripts.join("check-programmes.sh");
    std::fs::copy(&script, &copy).expect("copy the gate");
    let mut command = std::process::Command::new("bash");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GREENLIFT_") {
            command.env_remove(&key);
        }
    }
    command
        .env("GREENLIFT_HERDR", "off")
        .env("GREENLIFT_STATE_DIR", world.root.join("state"))
        .env("GREENLIFT_SESSION_ID", "test-session")
        .env("GIT_CONFIG_GLOBAL", world.root.join("gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .arg(&copy)
        .arg(BIN)
        .arg("origin/main")
        .output()
        .expect("the gate runs")
}

#[test]
fn the_ci_gate_exits_2_on_unallocated_ids_0_when_clean_and_23_without_the_refs() {
    let world = World::new("gate", MAP);
    world.write_ticket("f9-legacy");
    world.commit_all("legacy");
    world.push_main();
    git(&world.repo(), &["checkout", "-q", "-b", "feature"]);
    let made = world.new_ticket("91", &["--name", "Reserved"]);
    assert_eq!(made.status.code(), Some(0), "{}", text(&made.stderr));
    let stem = stem_of(&made);
    git(
        &world.repo(),
        &[
            "fetch",
            "-q",
            "origin",
            "+refs/programmes/ids/*:refs/programmes/ids/*",
        ],
    );
    world.write_ticket("f10-new");
    world.write_ticket("custom-ticket");

    let out = gate(&world);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.contains("numbered id f10 added after the allocator"),
        "{stderr}"
    );
    assert!(
        stderr.contains("id custom-ticket was never allocated"),
        "{stderr}"
    );
    assert!(!stderr.contains(&format!("{stem}.md:1:")), "{stderr}");
    assert!(!stderr.contains("f9-legacy.md:1:"), "{stderr}");

    let dir = world.programme_dir();
    std::fs::remove_file(dir.join("f10-new.md")).expect("remove");
    std::fs::remove_file(dir.join("custom-ticket.md")).expect("remove");
    let out = gate(&world);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));

    for name in git(
        &world.repo(),
        &[
            "for-each-ref",
            "--format=%(refname)",
            "refs/programmes/ids/",
        ],
    )
    .lines()
    {
        git(&world.repo(), &["update-ref", "-d", name]);
    }
    let out = gate(&world);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(23), "{stderr}");
    assert!(
        stderr.contains("unverified: id refs not fetched"),
        "{stderr}"
    );
}

/// The pair `new-ticket` tries first under `seed`.
fn first_pair(seed: &str) -> String {
    draw_pair(&mut generator(Some(seed)))
}

fn assert_redrawn(out: &Output, taken: &str) {
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_ne!(pair_of(out), taken);
    assert!(
        text(&out.stderr).contains("tries=2 outcome=ok"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_ref_only_push_from_a_worktree_passes_the_hook_that_refuses_a_branch_push() {
    let Some(greengate) = common::test_deps::greengate() else {
        return;
    };
    let world = World::new("hook", MAP);
    let repo = world.repo();
    std::fs::write(
        repo.join("greengate.conf"),
        "pre-push  always-refuse  *  block  false\n",
    )
    .expect("greengate.conf");
    world.commit_all("greengate.conf");
    world.push_main();

    // One environment for greengate, greenlift and the control push: the
    // developer's trust store is never written, and the hook shim runs the
    // chosen binary.
    let home = world.root.join("home");
    std::fs::create_dir_all(&home).expect("home");
    let config = home.join(".config");
    let gitconfig = world.root.join("gitconfig");
    // The shim runs this in place of greengate: it logs each call, so the test
    // sees that greenlift's own push went through the hook.
    let hook_log = world.root.join("hook.log");
    let logged_greengate = world.root.join("logged-greengate");
    std::fs::write(
        &logged_greengate,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
            hook_log.display(),
            greengate.display()
        ),
    )
    .expect("logged greengate");
    std::fs::set_permissions(&logged_greengate, std::fs::Permissions::from_mode(0o755))
        .expect("executable");
    let env = [
        ("HOME", home.to_str().expect("utf8")),
        ("XDG_CONFIG_HOME", config.to_str().expect("utf8")),
        ("XDG_STATE_HOME", home.to_str().expect("utf8")),
        ("XDG_DATA_HOME", home.to_str().expect("utf8")),
        ("GIT_CONFIG_GLOBAL", gitconfig.to_str().expect("utf8")),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_HOOKS_BIN", logged_greengate.to_str().expect("utf8")),
    ];

    for verb in ["init", "trust"] {
        let mut command = std::process::Command::new(&greengate);
        command.arg(verb).current_dir(&repo);
        // As `git_command` does: inherited from a git hook, these name the
        // developer's repository, and `init` would write its hooks there.
        for (variable, value) in git_command(&repo).get_envs() {
            if value.is_none() {
                command.env_remove(variable);
            }
        }
        let out = command
            .envs(env)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("greengate runs");
        assert!(
            out.status.success(),
            "greengate {verb}: {}{}",
            text(&out.stdout),
            text(&out.stderr)
        );
    }

    let worktree = world.root.join("linked");
    let linked = worktree.to_str().expect("utf8");
    git(
        &repo,
        &["worktree", "add", "-q", "-b", "feat/linked", linked],
    );
    std::fs::write(worktree.join("change.txt"), "change\n").expect("change");
    git(&worktree, &["add", "."]);
    git(&worktree, &["commit", "-q", "-m", "change"]);

    let mut ticket_env = env.to_vec();
    ticket_env.push(("GREENLIFT_ID_SEED", "81"));
    let made = world.greenlift(
        &["new-ticket", "demo", "--dir", linked, "--name", "Hooked"],
        &ticket_env,
    );
    assert_eq!(made.status.code(), Some(0), "{}", text(&made.stderr));
    assert_eq!(
        world.reserved_refs(),
        [format!("refs/programmes/ids/demo/{}", pair_of(&made))]
    );
    let hook_calls = std::fs::read_to_string(&hook_log).unwrap_or_default();
    assert!(
        hook_calls.contains("pre-push"),
        "greenlift's push skipped the hook: {hook_calls:?}"
    );

    // The control, without which the test would pass with no hook installed.
    // Not `git()`, which disables hooks.
    let push = git_command(&worktree)
        .args(["push", "origin", "HEAD:refs/heads/feat/linked"])
        .envs(env)
        .output()
        .expect("git runs");
    let said = format!("{}{}", text(&push.stdout), text(&push.stderr));
    assert!(!push.status.success(), "{said}");
    assert!(said.contains("always-refuse"), "{said}");
}

#[test]
fn an_expired_reservation_is_not_reused() {
    let world = World::new("expired", MAP);
    let taken = first_pair("82");
    world.reserve_by_hand(&taken, &format!("{taken}-old"), "2020-01-01");
    let reference = format!("refs/programmes/ids/demo/{taken}");
    let before = git(&world.origin, &["rev-parse", &reference]);
    let listed = text(&ids_of(&world, &[]).stdout);
    assert!(
        listed
            .lines()
            .any(|line| line.starts_with(&taken) && line.ends_with("expired")),
        "{listed}"
    );
    let out = world.new_ticket("82", &["--name", "Fresh"]);
    assert_redrawn(&out, &taken);
    assert_eq!(git(&world.origin, &["rev-parse", &reference]), before);
}

#[test]
fn an_id_held_by_an_unmerged_branch_is_not_handed_out_again() {
    let world = World::new("unmerged", MAP);
    world.push_main();
    let default = git(&world.repo(), &["branch", "--show-current"]);
    git(&world.repo(), &["checkout", "-q", "-b", "feature"]);
    let first = world.new_ticket("83", &["--name", "Unmerged"]);
    assert_eq!(first.status.code(), Some(0), "{}", text(&first.stderr));
    let file = format!("{}.md", stem_of(&first));
    world.commit_all("branch ticket");
    git(&world.repo(), &["push", "-q", "origin", "feature"]);
    git(&world.repo(), &["checkout", "-q", default.trim()]);
    assert!(!world.tickets().contains(&file), "{file}");
    let second = world.new_ticket("83", &["--name", "Unmerged"]);
    assert_redrawn(&second, &pair_of(&first));
}

/// A ref lock held on the forge, as a concurrent create holds it, costs a
/// redraw. Which words git answers with depends on its version (2.56 says
/// `reference already exists`); the unit tests of `ids::classify` pin each one
/// and say why it counts as taken.
#[test]
fn a_lost_server_side_race_redraws() {
    let world = World::new("locked", MAP);
    let taken = first_pair("84");
    let lock = world
        .origin
        .join(format!("refs/programmes/ids/demo/{taken}.lock"));
    std::fs::create_dir_all(lock.parent().expect("refs dir")).expect("refs dir");
    std::fs::write(&lock, "").expect("lock");
    let out = world.new_ticket("84", &["--name", "Raced"]);
    assert_redrawn(&out, &taken);
    assert_eq!(
        world.reserved_refs(),
        [format!("refs/programmes/ids/demo/{}", pair_of(&out))]
    );
    assert!(lock.exists(), "the lock was held for the whole run");
}
