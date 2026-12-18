//! `relais programme new-ticket` against a local bare-repo origin: the id a
//! ticket gets is held by a create-only ref, so no two runs share one, and an
//! origin that cannot be reached or refuses is reported with its own exit code.

use crate::common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_relais");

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
        let mut command = common::relais(BIN);
        command
            .env("RELAIS_STATE_DIR", self.root.join("state"))
            .env("RELAIS_ID_SEED", seed)
            .env("RELAIS_SESSION_ID", "test-session")
            // The pushes relais makes read no global or system git
            // config: no hooks path, template or credential helper of
            // the machine running the test.
            .env("GIT_CONFIG_GLOBAL", self.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["programme", "new-ticket", "demo", "--dir"])
            .arg(self.repo())
            .args(extra);
        for (key, value) in env {
            command.env(key, value);
        }
        command.output().expect("relais runs")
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
    let check = common::relais(BIN)
        .env("RELAIS_STATE_DIR", world.root.join("state"))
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
        let a = scope.spawn(|| world.new_ticket("11", &["--name", "Alpha"]));
        let b = scope.spawn(|| world.new_ticket("11", &["--name", "Beta"]));
        (a.join().expect("a"), b.join().expect("b"))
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
    let env = world.new_ticket_with("2", &["--name", "By env"], &[("RELAIS_REMOTE", "forge")]);
    assert_eq!(env.status.code(), Some(0), "{}", text(&env.stderr));
}
