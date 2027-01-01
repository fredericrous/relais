//! `greenlift programme list|frontier|show|check` through the real binary
//! (SPEC §31): a map and its tickets in a real git repository, queried the
//! way a session queries them. Every command runs with `GREENLIFT_STATE_DIR`
//! pointing at an empty read-only directory, which proves none of them
//! opens the ledger.

use crate::common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\n+++\n# Demo programme

## Destination

Ship the demo.
Then stop.

## Notes

Nothing yet.

## Decisions so far

- [Choose the store](A.md)

## Not yet specified

Nothing yet.

## Out of scope

- [A mobile app](E.md)
";

fn ticket(
    status: &str,
    blocked_by: &str,
    repos: Option<&str>,
    name: &str,
    resolution: Option<&str>,
) -> String {
    let repos = repos.map_or(String::new(), |r| format!("repos = {r}\n"));
    let resolution =
        resolution.map_or(String::new(), |text| format!("\n## Resolution\n\n{text}\n"));
    format!(
        "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"{status}\"\nblocked_by = {blocked_by}\n{repos}+++\n# {name}\n\n## Question\n\nWhich one?\n\n## Look at\n\nThe code.\n\n## Answer looks like\n\nA name.\n{resolution}"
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
    /// `<root>/alpha` holds the demo programme (A closed, B blocked by A,
    /// C blocked by D, D open, E out of scope); `<root>/other` is a second
    /// repository.
    fn new(tag: &str) -> Self {
        let scratch = short_temp_dir(&format!("prog-{tag}"));
        let root = scratch.to_path_buf();
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o555))
            .expect("read-only state");
        for repo in ["alpha", "other"] {
            std::fs::create_dir_all(root.join(repo)).expect("repo dir");
            git(&root.join(repo), &["init", "-q"]);
            git(
                &root.join(repo),
                &["commit", "-q", "--allow-empty", "-m", "init"],
            );
        }
        // The attributes line keeps `programme check` free of its missing-line
        // note, so these tests can assert an empty stderr.
        std::fs::write(
            root.join("alpha/.gitattributes"),
            "docs/programmes/*/map.md merge=programme-map\n",
        )
        .expect("attributes");
        let world = Self {
            _scratch: scratch,
            root,
            state,
        };
        std::fs::create_dir_all(world.dir()).expect("programme dir");
        world.write("map.md", MAP);
        world.write(
            "A.md",
            &ticket("closed", "[]", None, "Choose the store", Some("Decided.")),
        );
        world.write("B.md", &ticket("open", "[\"A\"]", None, "Name of B", None));
        world.write("C.md", &ticket("open", "[\"D\"]", None, "Name of C", None));
        world.write("D.md", &ticket("open", "[]", None, "Name of D", None));
        world.write(
            "E.md",
            &ticket("out-of-scope", "[]", None, "A mobile app", None),
        );
        world
    }

    fn dir(&self) -> PathBuf {
        self.root.join("alpha/docs/programmes/demo")
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.dir().join(file), text).expect("write");
    }

    fn greenlift(&self, args: &[&str]) -> Output {
        common::greenlift(BIN)
            .env("GREENLIFT_STATE_DIR", &self.state)
            .args(args)
            .output()
            .expect("greenlift runs")
    }

    fn programme(&self, args: &[&str]) -> Output {
        let dir = self.dir();
        let mut all = vec!["programme", args[0], dir.to_str().expect("utf8")];
        all.extend_from_slice(&args[1..]);
        self.greenlift(&all)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // Writable again so the scratch directory can be removed.
        let writable = std::fs::Permissions::from_mode(0o755);
        drop(std::fs::set_permissions(&self.state, writable)); // a failure only leaves the scratch directory behind
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn ids(stdout: &[u8]) -> Vec<String> {
    text(stdout)
        .lines()
        .map(|line| line.split('\t').next().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn the_frontier_lists_ready_tickets_and_follows_branches_and_resolutions() {
    let world = World::new("frontier");
    let out = world.programme(&["frontier"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "B\ttask/afk\talpha\tName of B\nD\ttask/afk\talpha\tName of D\n"
    );
    assert_eq!(ids(&out.stdout), ["B", "D"]);
    assert_eq!(text(&out.stderr), "");

    git(&world.root.join("alpha"), &["branch", "prog/demo/D"]);
    let out = world.programme(&["frontier"]);
    assert_eq!(ids(&out.stdout), ["B"]);
    let out = world.programme(&["frontier", "--all"]);
    assert_eq!(
        text(&out.stdout),
        "B\ttask/afk\talpha\tName of B\t\nD\ttask/afk\talpha\tName of D\tin-flight prog/demo/D 0m\n"
    );

    git(
        &world.root.join("alpha"),
        &["update-ref", "refs/remotes/origin/prog/demo/B", "HEAD"],
    );
    let out = world.programme(&["frontier"]);
    assert_eq!(text(&out.stdout), "");
    assert!(world.programme(&["check"]).status.success());

    git(
        &world.root.join("alpha"),
        &["update-ref", "-d", "refs/remotes/origin/prog/demo/B"],
    );
    git(&world.root.join("alpha"), &["branch", "-D", "prog/demo/D"]);
    world.write(
        "D.md",
        &ticket("closed", "[]", None, "Name of D", Some("Decided.")),
    );
    world.write(
        "map.md",
        &MAP.replace(
            "- [Choose the store](A.md)\n",
            "- [Choose the store](A.md)\n- [Name of D](D.md)\n",
        ),
    );
    let out = world.programme(&["frontier"]);
    assert_eq!(ids(&out.stdout), ["B", "C"]);
    assert_eq!(world.programme(&["check"]).status.code(), Some(0));
}

/// The diamond a drive runs (ADR-0080): A→B, A→D, B→C, D→C. Once A is
/// closed, B and D are ready together and run in parallel; C waits for
/// both. A regression pin: the frontier already behaves this way.
#[test]
fn a_diamond_frees_both_branches_then_their_join() {
    let world = World::new("diamond");
    world.write(
        "C.md",
        &ticket("open", "[\"B\", \"D\"]", None, "Name of C", None),
    );
    world.write("D.md", &ticket("open", "[\"A\"]", None, "Name of D", None));
    let decided = |closed: &[&str]| {
        let mut lines = String::from("- [Choose the store](A.md)\n");
        for id in closed {
            lines.push_str(&format!("- [Name of {id}]({id}.md)\n"));
        }
        MAP.replace("- [Choose the store](A.md)\n", &lines)
    };

    assert_eq!(world.programme(&["check"]).status.code(), Some(0));
    let out = world.programme(&["frontier"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        ids(&out.stdout),
        ["B", "D"],
        "after A, both branches are ready"
    );

    world.write(
        "B.md",
        &ticket("closed", "[\"A\"]", None, "Name of B", Some("Decided.")),
    );
    world.write("map.md", &decided(&["B"]));
    let out = world.programme(&["frontier"]);
    assert_eq!(ids(&out.stdout), ["D"], "C still waits for D");
    assert_eq!(world.programme(&["check"]).status.code(), Some(0));

    world.write(
        "D.md",
        &ticket("closed", "[\"A\"]", None, "Name of D", Some("Decided.")),
    );
    world.write("map.md", &decided(&["B", "D"]));
    let out = world.programme(&["frontier"]);
    assert_eq!(ids(&out.stdout), ["C"], "the join is ready once both close");
    assert_eq!(world.programme(&["check"]).status.code(), Some(0));
}

#[test]
fn an_empty_frontier_says_why_on_stderr_and_exits_zero() {
    let world = World::new("empty");
    git(&world.root.join("alpha"), &["branch", "prog/demo/B"]);
    git(&world.root.join("alpha"), &["branch", "prog/demo/D"]);
    let out = world.programme(&["frontier"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stdout), "");
    assert_eq!(
        text(&out.stderr),
        format!(
            "no open ticket is ready: 1 blocked, 2 in flight\nnext: greenlift programme show {}\n",
            world.dir().display()
        )
    );
    let out = world.programme(&["frontier", "--json"]);
    assert_eq!(text(&out.stdout), "[]\n");
}

#[test]
fn frontier_json_carries_the_ticket_fields() {
    let world = World::new("json");
    let out = world.programme(&["frontier", "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(rows[0]["id"], "B");
    assert_eq!(rows[0]["type"], "task");
    assert_eq!(rows[0]["repos"][0], "alpha");
    assert_eq!(rows[1]["name"], "Name of D");
}

#[test]
fn the_frontier_marks_a_factory_lane_ticket() {
    let world = World::new("lane");
    let plain = ticket("open", "[]", None, "Name of D", None);
    world.write(
        "D.md",
        &plain.replacen("+++\n", "+++\nlane = \"factory\"\n", 1),
    );
    let out = world.programme(&["frontier"]);
    assert_eq!(
        text(&out.stdout),
        "B\ttask/afk\talpha\tName of B\nD\ttask/afk\talpha\t[factory] Name of D\n"
    );
    let out = world.programme(&["frontier", "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(rows[0].get("lane"), None);
    assert_eq!(rows[1]["lane"], "factory");
}

#[test]
fn show_gives_the_destination_counts_blockers_and_branches() {
    let world = World::new("show");
    git(&world.root.join("alpha"), &["branch", "prog/demo/D"]);
    let out = world.programme(&["show"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "Destination\nShip the demo.\nThen stop.\n\n\
         Read from working-tree\n\n\
         open 3 (frontier 1, blocked 1, in flight 1), closed 1, out of scope 1\n\n\
         Blocked\n  Name of C (C): blocked by D\n\n\
         In flight\n  Name of D (D): prog/demo/D 0m\n\n\
         Decisions\n  Choose the store (A): Decided.\n"
    );
    let out = world.programme(&["show", "--json"]);
    let shown: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(shown["decisions"][0]["id"], "A");
    assert_eq!(shown["decisions"][0]["gist"], "Decided.");
    assert_eq!(shown["map_notes"], serde_json::json!([]));
    assert_eq!(shown["counts"]["in_flight"], 1);
    assert_eq!(shown["blocked"][0]["blocked_by"][0], "D");
    assert_eq!(shown["in_flight"][0]["branch"], "prog/demo/D");
}

#[test]
fn a_closed_ticket_needs_no_line_in_the_map_and_show_derives_the_list() {
    let world = World::new("derived");
    world.write(
        "map.md",
        &MAP.replace(
            "- [Choose the store](A.md)\n",
            "A hand-written \x1b[31mnote\n",
        ),
    );
    world.write(
        "T2.md",
        &ticket(
            "closed",
            "[]",
            None,
            "Second",
            Some("decided-by: agent\n\ngist: Two wins"),
        ),
    );
    world.write(
        "T10.md",
        &ticket("closed", "[]", None, "Tenth", Some(&"é".repeat(300))),
    );
    world.write(
        "T11.md",
        &ticket("closed", "[]", None, "Eleventh", Some("decided-by: agent")),
    );
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let out = world.programme(&["show"]);
    let shown = text(&out.stdout);
    let start = shown.find("\nDecisions\n").expect("section");
    let lines: Vec<&str> = shown[start..].lines().collect();
    assert_eq!(lines[2], "  Choose the store (A): Decided.");
    assert_eq!(lines[3], "  Second (T2): Two wins");
    assert!(lines[4].starts_with("  Tenth (T10): ééé") && lines[4].ends_with("..."));
    assert!(lines[4].chars().count() <= 80, "{}", lines[4]);
    assert_eq!(lines[5], "  Eleventh (T11): (no gist)");
    assert_eq!(lines[7], "Map notes (hand-written, from map.md)");
    assert_eq!(lines[8], "  A hand-written [31mnote");
    assert!(!shown.contains('\x1b'), "{shown:?}");
    let out = world.programme(&["show", "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(json["decisions"][3]["gist"], "");
    assert_eq!(
        json["decisions"][2]["gist"]
            .as_str()
            .map(|g| g.chars().count()),
        Some(300)
    );
    assert_eq!(json["map_notes"][0], "A hand-written \x1b[31mnote");
}

#[test]
fn check_still_needs_a_resolution_on_a_closed_ticket() {
    let world = World::new("no-resolution");
    world.write(
        "A.md",
        &ticket("closed", "[]", None, "Choose the store", None),
    );
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("closed ticket has no `## Resolution`"));
}

#[test]
fn check_accepts_the_valid_fixture_silently() {
    let world = World::new("valid");
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stdout), "");
    assert_eq!(text(&out.stderr), "");
    let out = world.programme(&["check", "--json"]);
    assert_eq!(
        text(&out.stdout),
        "{\"problems\":[],\"source\":\"working-tree\",\"warnings\":[]}\n"
    );
}

#[test]
fn check_reports_each_problem_with_path_and_line_and_nothing_on_stdout() {
    type Edit = fn(&World);
    let cases: [(&str, Edit, String); 4] = [
        (
            "cycle",
            |w| w.write("D.md", &ticket("open", "[\"C\"]", None, "Name of D", None)),
            "C.md:5: blocked_by cycle: C -> D -> C".to_string(),
        ),
        (
            "dangling",
            |w| w.write("B.md", &ticket("open", "[\"Z\"]", None, "Name of B", None)),
            "B.md:5: blocked_by names `Z`, which is not a ticket here".to_string(),
        ),
        (
            "blocked-by-out-of-scope",
            |w| {
                w.write(
                    "B.md",
                    &ticket("open", "[\"A\", \"E\"]", None, "Name of B", None),
                )
            },
            "B.md:5: open ticket is blocked by out-of-scope ticket `E`".to_string(),
        ),
        (
            "unknown-repo",
            |w| {
                w.write(
                    "D.md",
                    &ticket("open", "[]", Some("[\"ghost\"]"), "Name of D", None),
                )
            },
            "D.md:6: repos names `ghost`, which is not a git repository under the root \
             (nor the origin of exactly one); after a checkout rename, run one repos-only \
             sweep of docs/programmes to the checkout's directory name"
                .to_string(),
        ),
    ];
    for (tag, edit, expected) in cases {
        let world = World::new(&format!("bad-{tag}"));
        edit(&world);
        let out = world.programme(&["check"]);
        assert_eq!(out.status.code(), Some(2), "{tag}: {}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "", "{tag}");
        let (file, rest) = expected.split_once(':').expect("path");
        assert_eq!(
            text(&out.stderr),
            format!("{}:{rest}\n1 problems\n", world.dir().join(file).display()),
            "{tag}"
        );
    }
}

#[test]
fn check_follows_a_renamed_checkout_by_its_origin() {
    let world = World::new("renamed");
    git(
        &world.root.join("other"),
        &["remote", "add", "origin", "git@host:owner/old-name.git"],
    );
    world.write(
        "D.md",
        &ticket("open", "[]", Some("[\"old-name\"]"), "Name of D", None),
    );
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    // A second checkout with the same origin name makes it ambiguous.
    let twin = world.root.join("twin");
    std::fs::create_dir_all(&twin).expect("twin dir");
    git(&twin, &["init", "-q"]);
    git(
        &twin,
        &["remote", "add", "origin", "https://host/owner/old-name"],
    );
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        text(&out.stderr),
        format!(
            "{}:6: repos names `old-name`, which is not a git repository under the root \
             (nor the origin of exactly one); after a checkout rename, run one repos-only \
             sweep of docs/programmes to the checkout's directory name\n1 problems\n",
            world.dir().join("D.md").display()
        )
    );
}

#[test]
fn check_names_a_checkout_whose_origin_cannot_be_read() {
    let world = World::new("broken-origin");
    let config = world.root.join("other/.git/config");
    let was = std::fs::read_to_string(&config).expect("config");
    std::fs::write(&config, format!("{was}[oops\n")).expect("config");
    world.write(
        "D.md",
        &ticket("open", "[]", Some("[\"ghost\"]"), "Name of D", None),
    );
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    let first = stderr.lines().next().expect("a line");
    let expected = format!(
        "{}:1: could not read the origin of {}: fatal: bad config line ",
        world.dir().join("map.md").display(),
        // The root is named by its real path: macOS `/tmp` is a link.
        world
            .root
            .canonicalize()
            .expect("root")
            .join("other")
            .display()
    );
    assert!(first.starts_with(&expected), "{stderr}");
    assert!(
        first.contains("; to see why, run: git --git-dir="),
        "{stderr}"
    );
    assert!(first.ends_with("remote get-url origin"), "{stderr}");
}

#[test]
fn check_warns_without_failing_on_an_open_afk_ticket_missing_a_section() {
    for section in ["## Look at", "## Answer looks like"] {
        let world = World::new("warn");
        let full = ticket("open", "[]", None, "Name of D", None);
        let start = full.find(section).expect("section");
        let end = full[start + 2..]
            .find("\n## ")
            .map_or(full.len(), |n| start + 2 + n + 1);
        let trimmed = format!("{}{}", &full[..start], &full[end..]);
        assert!(!trimmed.contains(section));
        world.write("D.md", &trimmed);
        let out = world.programme(&["check"]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "");
        assert_eq!(
            text(&out.stderr),
            format!(
                "{}:7: warning: open afk ticket has no `{section}` section\n",
                world.dir().join("D.md").display()
            )
        );
        let out = world.programme(&["check", "--json"]);
        let found: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
        assert_eq!(found["problems"], serde_json::json!([]));
        assert_eq!(found["warnings"].as_array().map(Vec::len), Some(1));
        assert_eq!(found["warnings"][0]["line"], 7);
    }
}

#[test]
fn check_warns_without_failing_on_a_dated_ticket_reading_tmp() {
    let world = World::new("warn-tmp");
    let dated = ticket("open", "[]", None, "Name of D", None)
        .replace(
            "blocked_by = []\n",
            "blocked_by = []\ndue = \"2026-12-03\"\n",
        )
        .replace("The code.", "- `/tmp/x/waits.jsonl`: rows");
    world.write("D.md", &dated);
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    assert_eq!(
        text(&out.stderr),
        format!(
            "{}:16: warning: dated ticket (due 2026-12-03) reads `/tmp/x/waits.jsonl`, \
             which a reboot empties; record `Before-count: <n> (<date>)` under `## Look at`\n",
            world.dir().join("D.md").display()
        )
    );
    let out = world.programme(&["check", "--json"]);
    let found: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(found["problems"], serde_json::json!([]));
    assert_eq!(found["warnings"].as_array().map(Vec::len), Some(1));
    assert_eq!(found["warnings"][0]["line"], 16);

    world.write(
        "D.md",
        &dated.replace("rows\n", "rows\n- Before-count: 23 (2026-12-01)\n"),
    );
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stderr), "");
}

#[test]
fn check_does_not_warn_about_missing_sections_on_hitl_tickets() {
    let world = World::new("nowarn");
    let bare = "+++\ntype = \"task\"\nmode = \"hitl\"\nstatus = \"open\"\nblocked_by = []\n+++\n# Name of D\n\n## Question\n\nWhich?\n";
    world.write("D.md", bare);
    let out = world.programme(&["check"]);
    assert_eq!(text(&out.stderr), "");
}

#[test]
fn check_reports_every_problem_not_only_the_first() {
    let world = World::new("many");
    world.write(
        "B.md",
        &ticket("open", "[\"Z\", \"E\"]", None, "Name of B", None),
    );
    world.write("map.md", &MAP.replace("## Notes", "## Extra\n\n## Notes"));
    let out = world.programme(&["check", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let found: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(found["problems"].as_array().map(Vec::len), Some(2));
    assert!(
        text(&out.stderr).ends_with("2 problems\n"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn list_finds_the_maps_of_every_repository_under_the_root() {
    let world = World::new("list");
    let other = world.root.join("other/docs/programmes/second");
    std::fs::create_dir_all(&other).expect("dir");
    std::fs::write(
        other.join("map.md"),
        MAP.replace("Ship the demo.", "Second goal."),
    )
    .expect("map");
    std::fs::write(
        other.join("A.md"),
        ticket("closed", "[]", None, "Choose the store", Some("Decided.")),
    )
    .expect("ticket");
    std::fs::write(
        other.join("E.md"),
        ticket("out-of-scope", "[]", None, "A mobile app", None),
    )
    .expect("ticket");
    std::fs::write(
        other.join("F.md"),
        ticket("open", "[]", None, "Name of F", None),
    )
    .expect("ticket");
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        format!(
            "{root}/alpha/docs/programmes/demo/map.md\tShip the demo.\topen 3 frontier 2 closed 1\tworking-tree\tapproved  main: unread\n\
             {root}/other/docs/programmes/second/map.md\tSecond goal.\topen 1 frontier 1 closed 1\tworking-tree\tapproved  main: unread\n"
        )
    );
    let out = world.greenlift(&["programme", "list", "--root", root, "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(rows.as_array().map(Vec::len), Some(2));
    assert_eq!(rows[1]["frontier"], 1);
    assert_eq!(rows[1]["source"], "working-tree");
    assert_eq!(rows[1]["status"], "approved");
}

#[test]
fn a_linked_worktree_behaves_like_its_main_checkout() {
    let world = World::new("worktree");
    world.write(
        "D.md",
        &ticket("open", "[]", Some("[\"other\"]"), "Name of D", None),
    );
    git(&world.root.join("alpha"), &["add", "."]);
    git(
        &world.root.join("alpha"),
        &["commit", "-q", "-m", "programme"],
    );
    let linked = world.root.join("linked-copy");
    git(
        &world.root.join("alpha"),
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("utf8"),
            "-b",
            "side",
        ],
    );
    let dir = linked.join("docs/programmes/demo");
    let dir = dir.to_str().expect("utf8");

    let out = world.greenlift(&["programme", "check", dir]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr), "");

    let out = world.greenlift(&["programme", "frontier", dir]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "B\ttask/afk\talpha\tName of B\nD\ttask/afk\tother\tName of D\n"
    );
}

#[test]
fn an_unknown_ticket_type_is_reported_and_left_off_the_frontier() {
    let world = World::new("poetry");
    let poem = ticket("open", "[]", None, "Name of D", None).replace("\"task\"", "\"poetry\"");
    world.write("D.md", &poem);
    let out = world.programme(&["frontier"]);
    assert_eq!(ids(&out.stdout), ["B"]);
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(text(&out.stdout), "");
    let stderr = text(&out.stderr);
    let prefix = format!("{}:2: unknown type", world.dir().join("D.md").display());
    assert!(stderr.contains(&prefix), "{stderr}");
}

/// Commits on `branch` in `repo` with the committer date `epoch` (Unix seconds).
fn commit_dated(repo: &Path, branch: &str, epoch: i64) {
    let date = format!("{epoch} +0000");
    let out = git_command(repo)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "work",
        ])
        .env("GIT_COMMITTER_DATE", &date)
        .env("GIT_AUTHOR_DATE", &date)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "{}", text(&out.stderr));
    git(repo, &["branch", "-f", branch, "HEAD"]);
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64
}

#[test]
fn an_in_flight_ticket_shows_its_branch_last_commit_age() {
    let world = World::new("age");
    let alpha = world.root.join("alpha");
    commit_dated(&alpha, "prog/demo/D", unix_now() - 3 * 3600);

    let out = world.programme(&["frontier", "--all"]);
    assert_eq!(
        text(&out.stdout),
        "B\ttask/afk\talpha\tName of B\t\nD\ttask/afk\talpha\tName of D\tin-flight prog/demo/D 3h\n"
    );
    let fields: Vec<usize> = text(&out.stdout)
        .lines()
        .map(|line| line.split('\t').count())
        .collect();
    assert_eq!(fields, [5, 5]);
    let out = world.programme(&["show"]);
    assert!(text(&out.stdout).contains("In flight\n  Name of D (D): prog/demo/D 3h\n"));

    let out = world.programme(&["frontier", "--all", "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    let age = rows[1]["branch_age_secs"].as_i64().expect("integer");
    assert!((10_800..=10_860).contains(&age), "{age}");
    assert!(rows[0]["branch_age_secs"].is_null());
    let out = world.programme(&["show", "--json"]);
    let shown: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    let age = shown["in_flight"][0]["branch_age_secs"]
        .as_i64()
        .expect("integer");
    assert!((10_800..=10_860).contains(&age), "{age}");

    commit_dated(&alpha, "prog/demo/D", unix_now() + 7200);
    let out = world.programme(&["frontier", "--all"]);
    assert!(text(&out.stdout).ends_with("in-flight prog/demo/D 0m\n"));
    let out = world.programme(&["show", "--json"]);
    let shown: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(shown["in_flight"][0]["branch_age_secs"], 0);
}

#[test]
fn list_reads_maps_from_the_origin_default_branch() {
    let world = World::new("list-origin");
    let alpha = world.root.join("alpha");
    git(&alpha, &["add", "."]);
    git(&alpha, &["commit", "-q", "-m", "programme"]);
    let upstream = world.root.join("upstream.git");
    let upstream_s = upstream.to_str().expect("utf8");
    git(
        &world.root,
        &[
            "clone",
            "-q",
            "--bare",
            alpha.to_str().expect("utf8"),
            upstream_s,
        ],
    );
    // Upstream closes D and charts a second programme the checkout has not pulled.
    let pusher = world.root.join("pusher");
    git(
        &world.root,
        &["clone", "-q", upstream_s, pusher.to_str().expect("utf8")],
    );
    let demo = pusher.join("docs/programmes/demo");
    std::fs::write(
        demo.join("D.md"),
        ticket("closed", "[]", None, "Name of D", Some("Decided.")),
    )
    .expect("ticket");
    let later = pusher.join("docs/programmes/later");
    std::fs::create_dir_all(&later).expect("dir");
    std::fs::write(
        later.join("map.md"),
        MAP.replace("Ship the demo.", "Later goal."),
    )
    .expect("map");
    git(&pusher, &["add", "."]);
    git(&pusher, &["commit", "-q", "-m", "upstream"]);
    git(&pusher, &["push", "-q", "origin", "HEAD"]);
    std::fs::remove_dir_all(&pusher).expect("pusher gone");
    let branch = {
        let out = git_command(&alpha)
            .args(["branch", "--show-current"])
            .output()
            .expect("git runs");
        text(&out.stdout).trim().to_string()
    };
    git(&alpha, &["remote", "add", "origin", upstream_s]);
    git(&alpha, &["fetch", "-q", "origin"]);
    git(&alpha, &["remote", "set-head", "origin", &branch]);

    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        format!(
            "{root}/alpha/docs/programmes/demo/map.md\tShip the demo.\topen 2 frontier 2 closed 2\torigin/{branch}\tapproved  main: unread\n\
             {root}/alpha/docs/programmes/later/map.md\tLater goal.\topen 0 frontier 0 closed 0\torigin/{branch}\tapproved  main: unread\n"
        )
    );
    let out = world.greenlift(&["programme", "list", "--root", root, "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(rows[0]["source"], format!("origin/{branch}"));
}

#[test]
fn list_reads_the_files_when_origin_head_dangles() {
    let world = World::new("list-dangling");
    let alpha = world.root.join("alpha");
    git(
        &alpha,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/gone",
        ],
    );
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root, "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(rows.as_array().map(Vec::len), Some(1));
    assert_eq!(rows[0]["source"], "working-tree");
    assert_eq!(rows[0]["open"], 3);
}

#[test]
fn list_names_a_map_once_though_a_linked_worktree_holds_it() {
    let world = World::new("list-once");
    let alpha = world.root.join("alpha");
    git(&alpha, &["add", "."]);
    git(&alpha, &["commit", "-q", "-m", "programme"]);
    let linked = world.root.join("alpha-wt-x");
    git(
        &alpha,
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("utf8"),
            "-b",
            "side",
        ],
    );
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout).lines().count(),
        1,
        "{}",
        text(&out.stdout)
    );
}

/// Commits everything in `repo` with the committer and author date `epoch`.
fn commit_all_at(repo: &Path, epoch: i64, message: &str) {
    git(repo, &["add", "-A"]);
    let date = format!("{epoch} +0000");
    let out = git_command(repo)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            message,
        ])
        .env("GIT_COMMITTER_DATE", &date)
        .env("GIT_AUTHOR_DATE", &date)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "{}", text(&out.stderr));
}

/// `alpha` with its programme committed and a bare `upstream.git` as its
/// `origin`, fetched, `origin/HEAD` set. Returns the default branch name.
fn with_upstream(world: &World) -> String {
    let alpha = world.root.join("alpha");
    git(&alpha, &["add", "."]);
    git(&alpha, &["commit", "-q", "-m", "programme"]);
    let upstream = world.root.join("upstream.git");
    git(
        &world.root,
        &[
            "clone",
            "-q",
            "--bare",
            alpha.to_str().expect("utf8"),
            upstream.to_str().expect("utf8"),
        ],
    );
    let out = git_command(&alpha)
        .args(["branch", "--show-current"])
        .output()
        .expect("git runs");
    let branch = text(&out.stdout).trim().to_string();
    git(
        &alpha,
        &["remote", "add", "origin", upstream.to_str().expect("utf8")],
    );
    git(&alpha, &["fetch", "-q", "origin"]);
    git(&alpha, &["remote", "set-head", "origin", &branch]);
    branch
}

/// Commits `edit`'s changes to the upstream from a throwaway clone, so
/// `alpha` sees them only after it fetches.
fn push_upstream(world: &World, edit: impl FnOnce(&Path)) {
    let pusher = world.root.join("pusher");
    git(
        &world.root,
        &[
            "clone",
            "-q",
            world.root.join("upstream.git").to_str().expect("utf8"),
            pusher.to_str().expect("utf8"),
        ],
    );
    edit(&pusher.join("docs/programmes/demo"));
    git(&pusher, &["add", "-A"]);
    git(&pusher, &["commit", "-q", "-m", "upstream"]);
    git(&pusher, &["push", "-q", "origin", "HEAD"]);
    std::fs::remove_dir_all(&pusher).expect("pusher gone");
}

fn close_d(demo: &Path) {
    std::fs::write(
        demo.join("D.md"),
        ticket("closed", "[]", None, "Name of D", Some("Decided.")),
    )
    .expect("ticket");
}

fn json_of(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout).expect("json")
}

#[test]
fn list_fetches_origin_first_unless_told_not_to() {
    let world = World::new("fetch");
    with_upstream(&world);
    push_upstream(&world, close_d);
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root, "--json", "--no-fetch"]);
    assert_eq!(json_of(&out)[0]["closed"], 1, "{}", text(&out.stderr));
    let out = world.greenlift(&["programme", "list", "--root", root, "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(json_of(&out)[0]["closed"], 2);
    assert_eq!(
        text(&out.stderr),
        "",
        "a fetch that worked prints nothing off a terminal"
    );
}

#[test]
fn a_failed_fetch_is_named_and_the_last_fetch_is_read() {
    let world = World::new("fetch-fail");
    let branch = with_upstream(&world);
    let alpha = world.root.join("alpha");
    let missing = world.root.join("missing.git");
    git(
        &alpha,
        &[
            "remote",
            "set-url",
            "origin",
            missing.to_str().expect("utf8"),
        ],
    );
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root, "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        stderr.starts_with(&format!("greenlift: {}: fetch failed (", alpha.display())),
        "{stderr}"
    );
    assert!(stderr.contains("; reading the last fetch"), "{stderr}");
    assert!(
        stderr.ends_with("greenlift: run with --no-fetch to skip fetching\n"),
        "{stderr}"
    );
    assert_eq!(json_of(&out)[0]["source"], format!("origin/{branch}"));
}

#[test]
fn frontier_and_show_read_origin_when_the_checkout_has_no_local_work() {
    let world = World::new("frontier-origin");
    with_upstream(&world);
    push_upstream(&world, |demo| {
        close_d(demo);
        let later = demo.parent().expect("programmes").join("later");
        std::fs::create_dir_all(&later).expect("dir");
        std::fs::write(
            later.join("map.md"),
            MAP.replace("Ship the demo.", "Later."),
        )
        .expect("map");
    });
    let out = world.programme(&["frontier"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(ids(&out.stdout), ["B", "C"]);
    let out = world.programme(&["show", "--json", "--no-fetch"]);
    assert_eq!(json_of(&out)["counts"]["closed"], 2);

    let later = world.root.join("alpha/docs/programmes/later");
    assert!(!later.exists());
    let out = world.greenlift(&["programme", "frontier", later.to_str().expect("utf8")]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
}

#[test]
fn a_checkout_with_uncommitted_work_is_read_from_its_files() {
    let world = World::new("dirty");
    with_upstream(&world);
    push_upstream(&world, close_d);
    world.write("B.md", &ticket("open", "[\"A\"]", None, "B renamed", None));
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root, "--json"]);
    assert_eq!(
        json_of(&out)[0]["source"],
        "working-tree",
        "{}",
        text(&out.stderr)
    );
    let out = world.programme(&["frontier"]);
    assert_eq!(ids(&out.stdout), ["B", "D"]);
}

/// `path` with its symlinks resolved: git names a worktree by its real path.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().expect("exists")
}

/// The first column of each `list` row, resolved.
fn real_paths(stdout: &[u8]) -> Vec<PathBuf> {
    ids(stdout).iter().map(|p| real(Path::new(p))).collect()
}

#[test]
fn list_names_a_programme_charted_in_a_worktree_and_not_pushed() {
    let world = World::new("unpushed");
    with_upstream(&world);
    let alpha = world.root.join("alpha");
    let linked = world.root.join("alpha-wt-x");
    git(
        &alpha,
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("utf8"),
            "-b",
            "side",
        ],
    );
    let new = linked.join("docs/programmes/new");
    std::fs::create_dir_all(&new).expect("dir");
    std::fs::write(
        new.join("map.md"),
        MAP.replace("Ship the demo.", "New goal."),
    )
    .expect("map");
    commit_all_at(&linked, unix_now(), "chart");
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        real_paths(&out.stdout),
        [
            real(&world.root.join("alpha/docs/programmes/demo/map.md")),
            real(&linked.join("docs/programmes/new/map.md")),
        ]
    );
}

#[test]
fn the_newest_local_copy_wins_and_a_tie_goes_to_the_main_checkout() {
    let world = World::new("newest");
    with_upstream(&world);
    let alpha = world.root.join("alpha");
    let mut linked = Vec::new();
    for name in ["alpha-wt-a", "alpha-wt-b"] {
        let path = world.root.join(name);
        git(
            &alpha,
            &[
                "worktree",
                "add",
                "-q",
                path.to_str().expect("utf8"),
                "-b",
                name,
            ],
        );
        linked.push(path);
    }
    let edit = |checkout: &Path, name: &str, epoch: i64| {
        std::fs::write(
            checkout.join("docs/programmes/demo/B.md"),
            ticket("open", "[\"A\"]", None, name, None),
        )
        .expect("ticket");
        commit_all_at(checkout, epoch, name);
    };
    let now = unix_now();
    // Both copies are newer than origin's last change, which is now.
    edit(&linked[0], "B in a", now + 3600);
    edit(&linked[1], "B in b", now + 7200);
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root, "--no-fetch"]);
    assert_eq!(
        real_paths(&out.stdout),
        [real(&linked[1].join("docs/programmes/demo/map.md"))],
        "{}",
        text(&out.stderr)
    );
    edit(&alpha, "B in main", now + 7200);
    let out = world.greenlift(&["programme", "list", "--root", root, "--no-fetch"]);
    assert_eq!(
        real_paths(&out.stdout),
        [real(&alpha.join("docs/programmes/demo/map.md"))]
    );
}

#[test]
fn a_worktree_whose_branch_was_squash_merged_reads_origin() {
    let world = World::new("squashed");
    with_upstream(&world);
    let alpha = world.root.join("alpha");
    let linked = world.root.join("alpha-wt-s");
    git(
        &alpha,
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("utf8"),
            "-b",
            "side",
        ],
    );
    let renamed = ticket("open", "[\"A\"]", None, "B renamed", None);
    std::fs::write(linked.join("docs/programmes/demo/B.md"), &renamed).expect("ticket");
    commit_all_at(&linked, unix_now(), "rename B");
    // The same change lands upstream as a squash, then upstream closes D.
    push_upstream(&world, |demo| {
        std::fs::write(demo.join("B.md"), &renamed).expect("ticket");
    });
    push_upstream(&world, close_d);
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root, "--json"]);
    let rows = json_of(&out);
    assert_eq!(
        rows.as_array().map(Vec::len),
        Some(1),
        "{}",
        text(&out.stdout)
    );
    assert_eq!(
        rows[0]["source"],
        format!("origin/{}", {
            let out = git_command(&alpha)
                .args(["branch", "--show-current"])
                .output()
                .expect("git");
            text(&out.stdout).trim().to_string()
        })
    );
    assert_eq!(rows[0]["closed"], 2);
    let dir = linked.join("docs/programmes/demo");
    let out = world.greenlift(&["programme", "frontier", dir.to_str().expect("utf8")]);
    assert_eq!(ids(&out.stdout), ["B", "C"], "{}", text(&out.stderr));
}

fn poetry() -> String {
    ticket("open", "[]", None, "Name of X", None).replace("\"task\"", "\"poetry\"")
}

#[test]
fn check_tags_the_problems_it_read_from_origin() {
    let world = World::new("check-origin");
    let branch = with_upstream(&world);
    push_upstream(&world, |demo| {
        std::fs::write(demo.join("X.md"), poetry()).expect("ticket");
    });
    let out = world.programme(&["check", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let expected = format!(
        "{}:2: (origin/{branch}) unknown type",
        world.dir().join("X.md").display()
    );
    assert!(
        text(&out.stderr).contains(&expected),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(json_of(&out)["source"], format!("origin/{branch}"));
}

#[test]
fn check_reads_the_edits_being_made() {
    let world = World::new("check-edits");
    with_upstream(&world);
    world.write("X.md", &poetry());
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let expected = format!("{}:2: unknown type", world.dir().join("X.md").display());
    assert!(
        text(&out.stderr).contains(&expected),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn check_names_a_failed_fetch_before_its_problems() {
    let world = World::new("check-fetch-fail");
    with_upstream(&world);
    let missing = world.root.join("missing.git");
    git(
        &world.root.join("alpha"),
        &[
            "remote",
            "set-url",
            "origin",
            missing.to_str().expect("utf8"),
        ],
    );
    world.write("X.md", &poetry());
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    let mut lines = stderr.lines();
    assert!(
        lines.next().is_some_and(|l| l.starts_with("greenlift: ")),
        "{stderr}"
    );
    assert!(
        lines
            .next()
            .is_some_and(|l| l.starts_with("greenlift: run with --no-fetch")),
        "{stderr}"
    );
    assert!(
        lines.next().is_some_and(|l| l.contains(":2: unknown type")),
        "{stderr}"
    );
}

/// The processes of process group `pgid` whose command line matches `pattern`.
fn in_group(pgid: u32, pattern: &str) -> String {
    let out = std::process::Command::new("pgrep")
        .args(["-g", &pgid.to_string(), "-f", pattern])
        .output()
        .expect("pgrep runs");
    text(&out.stdout)
}

/// The `*.lock` files under `git_dir`'s top level and `refs/`.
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

/// How long the ctrl-c test waits for an event. It only bounds a failure: the
/// waits end on the event, so a loaded host costs time and never a pass.
const LOAD_BOUND: std::time::Duration = std::time::Duration::from_secs(60);

/// How long it waits for the group to empty after the signal. Below the
/// child's `sleep 60`, so a leaked `sleep` cannot end by itself and pass.
const EMPTY_BOUND: std::time::Duration = std::time::Duration::from_secs(30);

const RERUN: &str = "cargo test -p greenlift --test it a_ctrl_c_during_the_fetch -- --nocapture";

/// The stop must come well before the 10 s `FETCH_BACKSTOP`: greenlift dies of
/// SIGINT by itself, so this only tells that from waiting the backstop out.
const STOP_BOUND: std::time::Duration = std::time::Duration::from_secs(9);

/// Sends SIGKILL to a process group when dropped, so a failed assertion leaves
/// nothing running. `disarm` it once the group is seen empty: its pgid is then
/// free for another process.
struct KillGroup(Option<libc::pid_t>);

impl KillGroup {
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for KillGroup {
    fn drop(&mut self) {
        if let Some(pgid) = self.0 {
            // SAFETY: killpg only sends a signal to the group the test started.
            // The result is ignored on purpose: a teardown has nothing to
            // recover, and ESRCH (the group is already empty) is the usual answer.
            let _ = unsafe { libc::killpg(pgid, libc::SIGKILL) };
        }
    }
}

#[test]
fn a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock() {
    use std::os::unix::process::CommandExt;
    let world = World::new("sigint");
    with_upstream(&world);
    let alpha = world.root.join("alpha");
    // greenlift sets GIT_SSH_COMMAND itself, so the transport hangs here.
    git(
        &alpha,
        &[
            "config",
            "remote.origin.uploadpack",
            "sleep 60; git-upload-pack",
        ],
    );
    let root = world.root.to_str().expect("utf8");
    let mut child = common::greenlift(BIN)
        .env("GREENLIFT_STATE_DIR", &world.state)
        .args(["programme", "list", "--root", root])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .expect("greenlift starts");
    let pgid = child.id();
    let pgid_t = libc::pid_t::try_from(pgid).expect("pid fits");
    // A failed assertion must not leave the 60 s `sleep` and its locks behind.
    let mut kill_group = KillGroup(Some(pgid_t));
    let started = std::time::Instant::now();
    let deadline = std::time::Instant::now() + LOAD_BOUND;
    while in_group(pgid, "sleep 60").is_empty() || in_group(pgid, "fetch").is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "the fetch never started after {:?} (bound {LOAD_BOUND:?}); rerun: {RERUN}",
            started.elapsed()
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // SAFETY: killpg only sends a signal to the group this test started.
    let signalled = std::time::Instant::now();
    assert_eq!(unsafe { libc::killpg(pgid_t, libc::SIGINT) }, 0);
    let status = child.wait().expect("greenlift ends");
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(libc::SIGINT), "{status:?}");
    }
    let stopped_in = signalled.elapsed();
    eprintln!("ctrl-c stop took {stopped_in:?}");
    assert!(
        stopped_in < STOP_BOUND,
        "greenlift took {stopped_in:?} to stop on ctrl-c; it must not wait out the 10 s backstop (bound {STOP_BOUND:?}); rerun: {RERUN}"
    );
    let emptying = std::time::Instant::now();
    let deadline = emptying + EMPTY_BOUND;
    while !in_group(pgid, ".").is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "group not empty after {:?} (bound {EMPTY_BOUND:?}); rerun: {RERUN}; left behind: {}",
            emptying.elapsed(),
            in_group(pgid, ".")
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    kill_group.disarm();
    assert_eq!(locks_under(&alpha.join(".git")), Vec::<PathBuf>::new());
}

#[test]
fn a_worktree_older_than_origins_last_change_reads_origin() {
    let world = World::new("stale");
    with_upstream(&world);
    let alpha = world.root.join("alpha");
    let linked = world.root.join("alpha-wt-old");
    git(
        &alpha,
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("utf8"),
            "-b",
            "old",
        ],
    );
    std::fs::write(
        linked.join("docs/programmes/demo/B.md"),
        ticket("open", "[\"A\"]", None, "B, a week ago", None),
    )
    .expect("ticket");
    commit_all_at(&linked, unix_now() - 7 * 86_400, "old work");
    push_upstream(&world, close_d);
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root, "--json"]);
    let rows = json_of(&out);
    assert_eq!(
        rows.as_array().map(Vec::len),
        Some(1),
        "{}",
        text(&out.stdout)
    );
    assert_ne!(rows[0]["source"], "working-tree");
    assert_eq!(rows[0]["closed"], 2);
    let dir = linked.join("docs/programmes/demo");
    let out = world.greenlift(&["programme", "frontier", dir.to_str().expect("utf8")]);
    assert_eq!(ids(&out.stdout), ["B", "C"], "{}", text(&out.stderr));
}

#[test]
fn show_names_where_it_read_from() {
    let world = World::new("show-source");
    let branch = with_upstream(&world);
    push_upstream(&world, close_d);
    let out = world.programme(&["show"]);
    assert!(
        text(&out.stdout).contains(&format!("\n\nRead from origin/{branch}\n\n")),
        "{}",
        text(&out.stdout)
    );
    let out = world.programme(&["show", "--json", "--no-fetch"]);
    assert_eq!(json_of(&out)["source"], format!("origin/{branch}"));
}

#[test]
fn local_edits_older_than_origin_are_named_when_set_aside() {
    let world = World::new("set-aside");
    let branch = with_upstream(&world);
    world.write("X.md", &poetry());
    let old = std::process::Command::new("touch")
        .args(["-t", "202001010000"])
        .arg(world.dir().join("X.md"))
        .status()
        .expect("touch runs");
    assert!(old.success());
    push_upstream(&world, close_d);
    // Origin's copy is what is checked (its closed D is unlinked: exit 2);
    // the person's older edit is named, not silently skipped.
    let out = world.programme(&["check"]);
    let expected = format!(
        "greenlift: {}: local work older than origin/{branch}'s last change; reading origin/{branch} (commit or edit the files to read yours)\n",
        world.dir().display()
    );
    assert!(
        text(&out.stderr).contains(&expected),
        "{}",
        text(&out.stderr)
    );
}

/// A ready `task` ticket with `due`, written into the demo programme.
fn dated(name: &str, due: &str) -> String {
    ticket("open", "[]", None, name, None).replacen(
        "blocked_by = []\n",
        &format!("blocked_by = []\ndue = \"{due}\"\n"),
        1,
    )
}

#[test]
fn the_frontier_lists_due_tickets_first_and_marks_the_overdue() {
    let world = World::new("due");
    world.write("F.md", &dated("Name of F", "2999-01-01"));
    world.write("G.md", &dated("Name of G", "2000-01-01"));
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));

    let out = world.programme(&["frontier"]);
    assert_eq!(
        text(&out.stdout),
        "G\ttask/afk\talpha\t[overdue 2000-01-01] Name of G\n\
         F\ttask/afk\talpha\t[due 2999-01-01] Name of F\n\
         B\ttask/afk\talpha\tName of B\n\
         D\ttask/afk\talpha\tName of D\n"
    );

    let out = world.programme(&["frontier", "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(rows[0]["due"], "2000-01-01");
    assert_eq!(rows[0]["overdue"], true);
    assert_eq!(rows[0]["name"], "Name of G");
    assert_eq!(rows[1]["overdue"], false);
    assert!(rows[2]["due"].is_null(), "{}", rows[2]);
    assert!(rows[2]["overdue"].is_null(), "{}", rows[2]);
}

#[test]
fn an_in_flight_due_ticket_keeps_five_fields_and_its_mark() {
    let world = World::new("duefl");
    world.write("F.md", &dated("Name of F", "2000-01-01"));
    commit_dated(&world.root.join("alpha"), "prog/demo/F", unix_now() - 3600);
    let out = world.programme(&["frontier", "--all"]);
    let stdout = text(&out.stdout);
    let fields: Vec<usize> = stdout
        .lines()
        .map(|line| line.split('\t').count())
        .collect();
    assert_eq!(fields, [5, 5, 5], "{stdout}");
    assert!(
        stdout.starts_with(
            "F\ttask/afk\talpha\t[overdue 2000-01-01] Name of F\tin-flight prog/demo/F 1h\n"
        ),
        "{stdout}"
    );
}

#[test]
fn check_refuses_a_misplaced_or_malformed_due_at_its_line() {
    let world = World::new("duebad");
    world.write("F.md", &dated("Name of F", "2026-1-5"));
    world.write(
        "G.md",
        &dated("Name of G", "2026-11-19").replacen("type = \"task\"", "type = \"research\"", 1),
    );
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("F.md:6: due must be a date as \"YYYY-MM-DD\""),
        "{stderr}"
    );
    assert!(
        stderr.contains("G.md:6: due is only allowed on a task ticket"),
        "{stderr}"
    );
    assert_eq!(text(&out.stdout), "");
}

fn start_payload(source: Option<&str>, cwd: Option<&Path>) -> String {
    let mut payload = serde_json::json!({
        "hook_event_name": "SessionStart",
        "session_id": "s1",
    });
    if let Some(source) = source {
        payload["source"] = source.into();
    }
    if let Some(cwd) = cwd {
        payload["cwd"] = cwd.to_string_lossy().as_ref().into();
    }
    payload.to_string()
}

impl World {
    /// `greenlift hook` with `payload` on stdin; its exit code and stdout.
    fn hook(&self, payload: &str) -> (Option<i32>, String) {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = common::greenlift(BIN)
            .env("GREENLIFT_STATE_DIR", &self.state)
            .env("GREENLIFT_CONFIG_DIR", self.root.join("cfg"))
            .arg("hook")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("greenlift hook spawns");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(payload.as_bytes())
            .expect("write payload");
        let out = child.wait_with_output().expect("greenlift hook runs");
        (out.status.code(), text(&out.stdout))
    }
}

#[test]
fn a_fresh_session_start_prints_the_ready_tickets_as_one_json_line() {
    let world = World::new("hookstart");
    let cwd = world.root.join("alpha");
    for source in ["startup", "clear"] {
        let (code, stdout) = world.hook(&start_payload(Some(source), Some(&cwd)));
        assert_eq!(code, Some(0), "{source}");
        assert_eq!(stdout.lines().count(), 1, "{source}: {stdout}");
        let hook_output: serde_json::Value = serde_json::from_str(&stdout).expect("one JSON line");
        let output = &hook_output["hookSpecificOutput"];
        assert_eq!(output["hookEventName"], "SessionStart", "{stdout}");
        let context = output["additionalContext"].as_str().expect("context text");
        assert!(
            context.starts_with("greenlift/programmes: 2 ready in "),
            "{context}"
        );
        assert!(context.contains("- demo B: Name of B\n"), "{context}");
        assert!(context.contains("- demo D: Name of D\n"), "{context}");
        assert!(!context.contains("Name of C"), "{context}");
    }
}

#[test]
fn every_other_session_start_prints_nothing_and_exits_zero() {
    let world = World::new("hooksilent");
    let cwd = world.root.join("alpha");
    for source in ["resume", "compact", "fork"] {
        let (code, stdout) = world.hook(&start_payload(Some(source), Some(&cwd)));
        assert_eq!((code, stdout.as_str()), (Some(0), ""), "{source}");
    }
    let (code, stdout) = world.hook(&start_payload(Some("clear"), None));
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "no cwd");
    let (code, stdout) = world.hook(&start_payload(None, Some(&cwd)));
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "no source");
    let no_programmes = world.root.join("other");
    let (code, stdout) = world.hook(&start_payload(Some("clear"), Some(&no_programmes)));
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "no docs/programmes");
    let outside = world.root.join("not-a-repository");
    std::fs::create_dir_all(&outside).expect("plain directory");
    let (code, stdout) = world.hook(&start_payload(Some("clear"), Some(&outside)));
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "no repository");
}

fn modified_at(path: &Path) -> std::time::SystemTime {
    std::fs::metadata(path)
        .expect("index exists")
        .modified()
        .expect("mtime")
}

#[test]
fn a_session_start_takes_no_index_lock_and_leaves_every_index_untouched() {
    let world = World::new("hooklocks");
    let alpha = world.root.join("alpha");
    git(&alpha, &["add", "docs"]);
    git(&alpha, &["commit", "-q", "-m", "programme"]);
    let linked = world.root.join("linked");
    git(
        &alpha,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "side",
            linked.to_str().expect("utf8"),
        ],
    );
    // Rewriting a tracked file with the same bytes leaves its stat data
    // stale, which a plain `git status` answers by refreshing the index.
    for checkout in [&alpha, &linked] {
        let file = checkout.join("docs/programmes/demo/D.md");
        let content = std::fs::read(&file).expect("tracked file");
        std::fs::write(&file, content).expect("rewrite");
    }
    let indexes = [
        alpha.join(".git/index"),
        alpha.join(".git/worktrees/linked/index"),
    ];
    let before: Vec<_> = indexes.iter().map(|path| modified_at(path)).collect();
    let (code, stdout) = world.hook(&start_payload(Some("startup"), Some(&alpha)));
    assert_eq!(code, Some(0));
    assert!(stdout.contains("greenlift/programmes:"), "{stdout}");
    let after: Vec<_> = indexes.iter().map(|path| modified_at(path)).collect();
    // The unchanged `.git/index` mtimes are the evidence that nothing took
    // the lock: a lock file is gone again by the time the hook returns.
    assert_eq!(before, after);
}

/// Every `- <slug>: <locator>` line of the block that follows `header`.
fn locators(context: &str, header: &str) -> Vec<(String, String)> {
    context
        .lines()
        .skip_while(|line| *line != header)
        .skip(1)
        .take_while(|line| line.starts_with("- "))
        .filter_map(|line| {
            let (slug, rest) = line.strip_prefix("- ")?.split_once(": ")?;
            Some((slug.to_string(), rest.to_string()))
        })
        .collect()
}

fn sh(command: &str) -> String {
    let out = std::process::Command::new("sh")
        .args(["-c", command])
        .output()
        .expect("sh runs");
    assert!(out.status.success(), "{command}: {}", text(&out.stderr));
    text(&out.stdout)
}

#[test]
fn the_printed_locators_retrieve_the_copy_each_programme_was_selected_from() {
    let world = World::new("hooksource");
    let alpha = world.root.join("alpha");
    // `ghost` is held by origin only; `demo` is held by origin and edited
    // in a linked worktree, whose copy then conflicts with the main one.
    let ghost = alpha.join("docs/programmes/ghost");
    std::fs::create_dir_all(&ghost).expect("ghost dir");
    std::fs::write(
        ghost.join("map.md"),
        format!("{MAP}\n## Handoff\n\nResume from the ghost.\n"),
    )
    .expect("ghost map");
    std::fs::write(
        ghost.join("A.md"),
        ticket("closed", "[]", None, "Ghost A", Some("Decided.")),
    )
    .expect("ghost A");
    std::fs::write(
        ghost.join("G.md"),
        ticket("open", "[\"A\"]", None, "Ghost ticket G", None),
    )
    .expect("ghost G");
    git(&alpha, &["add", "docs"]);
    git(&alpha, &["commit", "-q", "-m", "programmes"]);
    git(&alpha, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(&alpha, &["rm", "-q", "-r", "docs/programmes/ghost"]);
    git(&alpha, &["commit", "-q", "-m", "drop ghost locally"]);
    let linked = world.root.join("linked");
    git(
        &alpha,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "side",
            linked.to_str().expect("utf8"),
        ],
    );
    let copy = linked.join("docs/programmes/demo");
    std::fs::write(
        copy.join("D.md"),
        ticket("open", "[]", None, "Worktree copy of D", None),
    )
    .expect("edit D in the worktree");
    std::fs::write(
        copy.join("map.md"),
        format!("{MAP}\n## Handoff\n\nResume from the worktree.\n"),
    )
    .expect("edit map in the worktree");

    let (code, stdout) = world.hook(&start_payload(Some("clear"), Some(&alpha)));
    assert_eq!(code, Some(0));
    let hook_output: serde_json::Value = serde_json::from_str(&stdout).expect("one JSON line");
    let context = hook_output["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("context")
        .to_string();
    assert!(
        context.contains("- demo D: Worktree copy of D\n"),
        "{context}"
    );
    assert!(context.contains("- ghost G: Ghost ticket G\n"), "{context}");

    let tickets: Vec<(String, String)> = locators(&context, "drive:")
        .into_iter()
        .map(|(slug, line)| {
            let (drive, locator) = line.split_once("; tickets in ").expect("a locator");
            assert!(
                drive.contains(" drive: ") && drive.contains("ready: resume "),
                "{context}"
            );
            (slug, locator.to_string())
        })
        .collect();
    let demo = &tickets
        .iter()
        .find(|(slug, _)| slug == "demo")
        .expect("demo")
        .1;
    assert_eq!(
        Path::new(demo),
        copy.canonicalize().expect("copy exists"),
        "{context}"
    );
    let selected = std::fs::read_to_string(Path::new(demo).join("D.md")).expect("selected D");
    assert!(selected.contains("Worktree copy of D"));
    let ghost_locator = &tickets
        .iter()
        .find(|(slug, _)| slug == "ghost")
        .expect("ghost")
        .1;
    assert!(ghost_locator.starts_with("git -C "), "{context}");
    assert!(sh(ghost_locator).contains("Ghost ticket G"), "{context}");

    let handoffs = locators(&context, "handoff:");
    let handoff_of = |slug: &str| {
        handoffs
            .iter()
            .find(|(name, _)| name == slug)
            .unwrap_or_else(|| panic!("{slug} has a pointer: {context}"))
            .1
            .clone()
    };
    let demo_pointer = handoff_of("demo");
    let demo_map = demo_pointer
        .split(' ')
        .find(|word| word.ends_with("map.md"))
        .expect("a map locator");
    assert!(std::fs::read_to_string(demo_map)
        .expect("selected map")
        .contains("Resume from the worktree."));
    let ghost_pointer = handoff_of("ghost");
    let command = ghost_pointer
        .strip_prefix("run ")
        .and_then(|rest| rest.split_once("; its ## Handoff says where"))
        .map(|(command, _)| command)
        .unwrap_or_else(|| panic!("a run-this pointer: {ghost_pointer}"));
    assert!(
        sh(command).contains("Resume from the ghost."),
        "{ghost_pointer}"
    );
}

/// A repository under `root` holding one programme, `demo`, with one ready
/// ticket; its map carries a `## Handoff` and is committed at `epoch`.
fn repository_with_programme(root: &Path, name: &str, epoch: i64) {
    let repo = root.join(name);
    let programme = repo.join("docs/programmes/demo");
    std::fs::create_dir_all(&programme).expect("programme dir");
    git(&repo, &["init", "-q"]);
    let map = format!("{MAP}\n## Handoff\n\nNext: B in {name}.\n");
    std::fs::write(programme.join("map.md"), map).expect("map");
    std::fs::write(
        programme.join("B.md"),
        ticket("open", "[]", None, &format!("Ready in {name}"), None),
    )
    .expect("ticket");
    git(&repo, &["add", "-A"]);
    let date = format!("{epoch} +0000");
    let out = git_command(&repo)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "programme",
        ])
        .env("GIT_COMMITTER_DATE", &date)
        .env("GIT_AUTHOR_DATE", &date)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "{}", text(&out.stderr));
}

#[test]
fn a_session_start_outside_a_repository_summarises_the_children_and_expands_the_latest_handoff() {
    let world = World::new("hookoutside");
    let scratch = short_temp_dir("prog-outside-root");
    let root = scratch.to_path_buf();
    repository_with_programme(&root, "a-older", 1_700_000_000);
    repository_with_programme(&root, "z-newer", 1_700_100_000);
    let (code, stdout) = world.hook(&start_payload(Some("clear"), Some(&root)));
    assert_eq!(code, Some(0), "{stdout}");
    let hook_output: serde_json::Value = serde_json::from_str(&stdout).expect("one JSON line");
    let context = hook_output["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("context text");
    assert!(
        context.contains("ready in 2 repositories under"),
        "{context}"
    );
    assert!(context.contains("- z-newer: 1 ready; cd "), "{context}");
    assert!(context.contains("- a-older: 1 ready; cd "), "{context}");
    assert!(
        context.contains("expanded: z-newer (latest ## Handoff among those read)\n"),
        "{context}"
    );
    assert!(
        context.contains("- demo B: Ready in z-newer\n"),
        "{context}"
    );
    assert!(!context.contains("- demo B: Ready in a-older"), "{context}");
    assert!(
        context.contains("the ## Handoff in ")
            && context.contains("z-newer/docs/programmes/demo/map.md"),
        "{context}"
    );
}

fn open_ticket(name: &str) -> String {
    ticket("open", "[]", None, name, None)
}

#[test]
fn check_refuses_two_tickets_sharing_a_number_and_names_the_next_free_one() {
    let world = World::new("dup-ids");
    world.write("f12-a.md", &open_ticket("First"));
    world.write("f12-b.md", &open_ticket("Second"));
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    let dir = world.dir();
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains(&format!(
            "{}:1: id f12 is also used by {}; renumber to f13\n",
            dir.join("f12-b.md").display(),
            dir.join("f12-a.md").display()
        )),
        "{stderr}"
    );
}

#[test]
fn a_bare_id_collides_but_a_longer_number_and_an_assets_directory_do_not() {
    let world = World::new("dup-prefix");
    world.write("f11.md", &open_ticket("Bare"));
    world.write("f11-x.md", &open_ticket("Suffixed"));
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("id f11 is also used by"));

    let world = World::new("dup-longer");
    world.write("f110-a.md", &open_ticket("Long"));
    world.write("f11-x.md", &open_ticket("Short"));
    std::fs::create_dir(world.dir().join("f18-assets")).expect("assets dir");
    world.write("f18-x.md", &open_ticket("Eighteen"));
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr), "");
}

fn commit_all(world: &World, message: &str) {
    let repo = world.root.join("alpha");
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", message]);
}

/// The programme committed on `trunk`, the working tree on `feature`
/// branched from it, `HEAD` on `feature`.
fn world_with_trunk_and_feature(tag: &str, base: &[&str]) -> World {
    let world = World::new(tag);
    for file in base {
        world.write(file, &open_ticket(file));
    }
    let repo = world.root.join("alpha");
    git(&repo, &["checkout", "-q", "-b", "trunk"]);
    commit_all(&world, "base");
    git(&repo, &["checkout", "-q", "-b", "feature"]);
    world
}

fn check_with_trunk(world: &World) -> Output {
    world.programme(&["check", "--no-fetch", "--with-ref", "trunk"])
}

#[test]
fn with_ref_refuses_an_id_the_ref_took_since_the_merge_base() {
    let world = world_with_trunk_and_feature("ref-taken", &[]);
    let repo = world.root.join("alpha");
    git(&repo, &["checkout", "-q", "trunk"]);
    world.write("f71-a.md", &open_ticket("On trunk"));
    commit_all(&world, "trunk adds f71-a");
    git(&repo, &["checkout", "-q", "feature"]);
    world.write("f71-b.md", &open_ticket("On feature"));
    assert!(world.programme(&["check", "--no-fetch"]).status.success());
    let out = check_with_trunk(&world);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    assert!(text(&out.stderr).contains("f71-b.md:1: id f71 is also used by"));
}

#[test]
fn with_ref_lets_a_branch_rename_one_of_an_existing_pair() {
    let world = world_with_trunk_and_feature("ref-rename", &["f71-a.md", "f71-b.md"]);
    let repo = world.root.join("alpha");
    git(&repo, &["checkout", "-q", "trunk"]);
    world.write("f80-a.md", &open_ticket("Unrelated"));
    commit_all(&world, "trunk adds f80-a");
    git(&repo, &["checkout", "-q", "feature"]);
    assert_eq!(
        world.programme(&["check", "--no-fetch"]).status.code(),
        Some(2)
    );
    git(
        &repo,
        &[
            "mv",
            "docs/programmes/demo/f71-a.md",
            "docs/programmes/demo/f72-a.md",
        ],
    );
    let out = check_with_trunk(&world);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
}

#[test]
fn with_ref_catches_a_number_the_ref_reached_by_renaming() {
    let world = world_with_trunk_and_feature("ref-renamed", &["f70-x.md"]);
    let repo = world.root.join("alpha");
    git(&repo, &["checkout", "-q", "trunk"]);
    git(
        &repo,
        &[
            "mv",
            "docs/programmes/demo/f70-x.md",
            "docs/programmes/demo/f71-x.md",
        ],
    );
    commit_all(&world, "trunk renames f70-x to f71-x");
    git(&repo, &["checkout", "-q", "feature"]);
    world.write("f71-y.md", &open_ticket("On feature"));
    let out = check_with_trunk(&world);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("f71-y.md:1: id f71 is also used by"));
}

#[test]
fn with_ref_reads_the_branch_tickets_when_the_programme_is_read_from_origin() {
    let world = World::new("ref-origin-newer");
    let branch = with_upstream(&world);
    let alpha = world.root.join("alpha");
    git(&alpha, &["checkout", "-q", "-b", "feature"]);
    world.write("f71-b.md", &open_ticket("On feature"));
    git(&alpha, &["add", "-A"]);
    // The branch's work is older than origin's, so `check` reads origin.
    let committed = git_command(&alpha)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "feature adds f71-b",
        ])
        .env("GIT_COMMITTER_DATE", "2001-01-01T00:00:00Z")
        .env("GIT_AUTHOR_DATE", "2001-01-01T00:00:00Z")
        .status()
        .expect("git runs");
    assert!(committed.success());
    push_upstream(&world, |demo| {
        std::fs::write(demo.join("f71-a.md"), open_ticket("On main")).expect("ticket");
    });
    let rev = format!("origin/{branch}");
    let out = world.programme(&["check", "--json", "--with-ref", &rev]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert_eq!(
        json_of(&out)["source"],
        rev.as_str(),
        "the programme is read from origin"
    );
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains(&format!(
            "f71-b.md:1: id f71 is also used by {} on {rev}; renumber to f72\n",
            world.dir().join("f71-a.md").display()
        )),
        "{stderr}"
    );
}

#[test]
fn with_ref_refuses_an_empty_or_dash_ref_before_reading_anything() {
    let world = World::new("ref-usage");
    // With no map.md, a check that read the directory first would fail
    // with another message.
    std::fs::remove_file(world.dir().join("map.md")).expect("remove map.md");
    for rev in ["", "-x"] {
        let out = world.programme(&["check", "--no-fetch", &format!("--with-ref={rev}")]);
        assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
        assert!(
            text(&out.stderr).contains("a ref is not empty and does not start with `-`"),
            "{}",
            text(&out.stderr)
        );
    }
}

#[test]
fn with_ref_sharing_no_history_exits_one_with_the_hint() {
    let world = world_with_trunk_and_feature("ref-orphan", &[]);
    let repo = world.root.join("alpha");
    git(&repo, &["checkout", "-q", "--orphan", "lonely"]);
    commit_all(&world, "unrelated root");
    git(&repo, &["checkout", "-q", "feature"]);
    let out = world.programme(&["check", "--no-fetch", "--with-ref", "lonely"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    let stderr = text(&out.stderr);
    let lines: Vec<&str> = stderr
        .lines()
        .filter(|line| line.starts_with("greenlift:"))
        .collect();
    assert_eq!(lines.len(), 1, "{stderr}");
    assert!(
        lines[0].contains("is lonely a ref sharing history with HEAD?"),
        "{stderr}"
    );
}

#[test]
fn with_ref_naming_no_ref_exits_one_with_one_greenlift_line() {
    let world = world_with_trunk_and_feature("ref-missing", &[]);
    let out = world.programme(&["check", "--no-fetch", "--with-ref", "no-such-ref"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    let stderr = text(&out.stderr);
    let lines: Vec<&str> = stderr
        .lines()
        .filter(|line| line.starts_with("greenlift:"))
        .collect();
    assert_eq!(lines.len(), 1, "{stderr}");
    assert!(lines[0].contains("no-such-ref"), "{stderr}");
}

fn front_matter(body: &str) -> String {
    MAP.replacen(
        "+++\nstatus = \"approved\"\napproved = \"2026-12-03\"\n+++\n",
        body,
        1,
    )
}

#[test]
fn a_front_matter_block_leaves_the_section_line_numbers_alone() {
    let world = World::new("map-lines");
    // The block is four lines; a repeated section is reported on its own line.
    world.write("map.md", &MAP.replace("## Notes", "## Notes\n\n## Notes"));
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("map.md:14: section `## Notes` appears twice"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn check_rejects_each_invalid_map_front_matter_with_its_line() {
    let cases: [(&str, &str, &str); 7] = [
        (
            "empty",
            "+++\n+++\n",
            "map.md:2: frontmatter has no `status`",
        ),
        (
            "malformed",
            "+++\nstatus = \n+++\n",
            "map.md:2: invalid frontmatter",
        ),
        (
            "unknown-status",
            "+++\nstatus = \"maybe\"\n+++\n",
            "map.md:2: unknown status `maybe`",
        ),
        (
            "legacy-value",
            "+++\nstatus = \"legacy\"\n+++\n",
            "map.md:2: unknown status `legacy`",
        ),
        (
            "unknown-key",
            "+++\nstatus = \"proposed\"\nowner = \"x\"\n+++\n",
            "map.md:3: unknown frontmatter key `owner`",
        ),
        (
            "no-date",
            "+++\nstatus = \"approved\"\n+++\n",
            "map.md:2: an approved or done map needs `approved",
        ),
        (
            "unquoted-date",
            "+++\nstatus = \"approved\"\napproved = 2026-12-03\n+++\n",
            "map.md:3: approved must be a quoted date",
        ),
    ];
    for (tag, block, expected) in cases {
        let world = World::new(&format!("mapfm-{tag}"));
        world.write("map.md", &front_matter(block));
        let out = world.programme(&["check"]);
        assert_eq!(out.status.code(), Some(2), "{tag}: {}", text(&out.stderr));
        assert!(
            text(&out.stderr).contains(expected),
            "{tag}: {}",
            text(&out.stderr)
        );
        let root = world.root.to_str().expect("utf8");
        let out = world.greenlift(&["programme", "next", "--from", "alpha:demo", "--root", root]);
        assert_eq!(out.status.code(), Some(2), "{tag}");
        assert_eq!(text(&out.stdout), "", "{tag}");
        assert!(
            text(&out.stderr).contains("demo has invalid map status"),
            "{tag}: {}",
            text(&out.stderr)
        );
    }
}

#[test]
fn check_warns_about_a_map_without_status_and_a_done_map_with_open_tickets() {
    let world = World::new("mapwarn");
    world.write("map.md", &front_matter(""));
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains(
            "map.md:1: warning: map has no status; its first lines should be +++ / status = \"approved\" / approved = \"YYYY-MM-DD\" / +++"
        ),
        "{}",
        text(&out.stderr)
    );
    world.write(
        "map.md",
        &front_matter("+++\nstatus = \"done\"\napproved = \"2026-12-03\"\n+++\n"),
    );
    let out = world.programme(&["check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("map.md:1: warning: map is done but"));
}

#[test]
fn check_json_on_a_map_without_front_matter_reports_no_problem() {
    let world = World::new("mapjsonlegacy");
    world.write("map.md", &front_matter(""));
    let out = world.programme(&["check", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(report["problems"], serde_json::json!([]));
    assert_eq!(report["warnings"].as_array().map(Vec::len), Some(1));
}

#[test]
fn list_ends_each_row_with_the_map_status() {
    let world = World::new("liststatus");
    let root = world.root.to_str().expect("utf8").to_string();
    let first_row = |world: &World| {
        let out = world.greenlift(&["programme", "list", "--root", &root]);
        text(&out.stdout)
            .lines()
            .next()
            .and_then(|row| row.rsplit('\t').next())
            .unwrap_or_default()
            .replace("  main: unread", "")
    };
    assert_eq!(first_row(&world), "approved");
    world.write("map.md", &front_matter(""));
    assert_eq!(first_row(&world), "legacy");
    world.write("map.md", &front_matter("+++\nstatus = \"x\"\n+++\n"));
    assert_eq!(first_row(&world), "invalid");
    world.write("map.md", &front_matter("+++\nstatus = \"proposed\"\n+++\n"));
    let out = world.greenlift(&["programme", "list", "--root", &root, "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(rows[0]["status"], "proposed");
}

#[test]
fn next_skips_maps_that_are_not_runnable_and_names_why_for_from() {
    let world = World::new("nextstatus");
    let root = world.root.to_str().expect("utf8").to_string();
    for (block, line, code) in [
        (
            "+++\nstatus = \"proposed\"\n+++\n",
            "demo is proposed: approve it first (programme skill, Chart step 5)",
            22,
        ),
        (
            "+++\nstatus = \"abandoned\"\n+++\n",
            "demo is abandoned: file new work in the follow-ups map",
            22,
        ),
        (
            "+++\nstatus = \"done\"\napproved = \"2026-12-03\"\n+++\n",
            "demo is done: nothing left to pick",
            22,
        ),
        (
            "+++\nstatus = \"bad\"\n+++\n",
            "demo has invalid map status: run greenlift programme check ",
            2,
        ),
    ] {
        world.write("map.md", &front_matter(block));
        let out = world.greenlift(&["programme", "next", "--root", &root]);
        assert_eq!(out.status.code(), Some(22), "{line}");
        assert!(text(&out.stdout).starts_with("parked:"), "{line}");
        let printed = !line.contains("abandoned") && !line.contains("is done");
        assert_eq!(
            text(&out.stderr).contains(line),
            printed,
            "{}",
            text(&out.stderr)
        );
        let out = world.greenlift(&["programme", "next", "--from", "alpha:demo", "--root", &root]);
        assert_eq!(out.status.code(), Some(code), "{line}");
        assert_eq!(text(&out.stdout), "", "{line}");
        assert!(text(&out.stderr).contains(line), "{}", text(&out.stderr));
    }
    world.write("map.md", &front_matter(""));
    let out = world.greenlift(&["programme", "next", "--root", &root]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stdout).starts_with("alpha demo drive"));
}

#[test]
fn next_from_parks_on_a_runnable_map_while_another_map_has_invalid_front_matter() {
    let world = World::new("nextparked");
    let root = world.root.to_str().expect("utf8").to_string();
    for finished in ["B.md", "C.md", "D.md"] {
        std::fs::remove_file(world.dir().join(finished)).expect("remove ticket");
    }
    let broken = world.root.join("other/docs/programmes/broken");
    std::fs::create_dir_all(&broken).expect("dir");
    std::fs::write(
        broken.join("map.md"),
        front_matter("+++\nstatus = \"bad\"\n+++\n"),
    )
    .expect("map");
    for args in [
        vec!["programme", "next", "--from", "alpha:demo", "--root", &root],
        vec!["programme", "next", "--root", &root],
    ] {
        let out = world.greenlift(&args);
        assert_eq!(
            out.status.code(),
            Some(22),
            "{args:?}: {}",
            text(&out.stderr)
        );
        assert!(
            text(&out.stdout).starts_with("parked:"),
            "{}",
            text(&out.stdout)
        );
        let stderr = text(&out.stderr);
        assert!(
            stderr.contains("broken has invalid map status: run greenlift programme check "),
            "{stderr}"
        );
        assert!(stderr.contains("may be partial"), "{stderr}");
    }
}

#[test]
fn session_start_skips_unrunnable_maps_and_names_the_proposed_ones() {
    let world = World::new("hookstatus");
    let cwd = world.root.join("alpha");
    let blocks = [
        ("drafted", "+++\nstatus = \"proposed\"\n+++\n"),
        ("dropped", "+++\nstatus = \"abandoned\"\n+++\n"),
        (
            "finished",
            "+++\nstatus = \"done\"\napproved = \"2026-12-03\"\n+++\n",
        ),
        ("broken", "+++\nstatus = \"bad\"\n+++\n"),
    ];
    for (slug, block) in blocks {
        let dir = cwd.join("docs/programmes").join(slug);
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("map.md"), front_matter(block)).expect("map");
        std::fs::write(
            dir.join("Z.md"),
            ticket("open", "[]", None, "Hidden ticket", None),
        )
        .expect("ticket");
    }
    let (code, stdout) = world.hook(&start_payload(Some("clear"), Some(&cwd)));
    assert_eq!(code, Some(0));
    let hook_output: serde_json::Value = serde_json::from_str(&stdout).expect("one JSON line");
    let context = hook_output["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("context text");
    assert!(
        context.starts_with("greenlift/programmes: 2 ready in "),
        "{context}"
    );
    assert!(!context.contains("Hidden ticket"), "{context}");
    assert!(
        context.contains("awaiting approval: drafted (proposed; approve to list tickets)"),
        "{context}"
    );
    assert!(!context.contains("dropped"), "{context}");
    assert!(
        context.contains("1 programme could not be read; run greenlift programme check"),
        "{context}"
    );
}

/// Commits `name` with `body` on the checked-out branch of `repo`.
fn commit_file(repo: &Path, name: &str, body: &str, message: &str) {
    std::fs::write(repo.join(name), body).expect("write");
    git(repo, &["add", name]);
    git(
        repo,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            message,
        ],
    );
}

#[test]
fn a_prog_branch_whose_work_is_on_the_default_branch_holds_no_ticket() {
    let world = World::new("merged-branch");
    let alpha = world.root.join("alpha");
    git(&alpha, &["update-ref", "refs/remotes/origin/main", "HEAD"]);

    // A fresh claim: no commit of its own, still in flight.
    git(&alpha, &["branch", "prog/demo/D"]);
    assert_eq!(ids(&world.programme(&["frontier"]).stdout), ["B"]);

    // Work on the branch that main does not hold: still in flight.
    let current = text(
        &git_command(&alpha)
            .args(["branch", "--show-current"])
            .output()
            .expect("git")
            .stdout,
    );
    let current = current.trim().to_string();
    git(
        &alpha,
        &["checkout", "-q", "-b", "prog/demo/D-work", "prog/demo/D"],
    );
    commit_file(&alpha, "work.txt", "done\n", "work");
    git(&alpha, &["branch", "-f", "prog/demo/D", "HEAD"]);
    git(&alpha, &["checkout", "-q", &current]);
    assert_eq!(ids(&world.programme(&["frontier"]).stdout), ["B"]);

    // Main lands the same change under another sha (a squash): ready again.
    // another message, so the sha differs even within one second
    commit_file(&alpha, "work.txt", "done\n", "squash");
    git(&alpha, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert_eq!(ids(&world.programme(&["frontier"]).stdout), ["B", "D"]);
}

#[test]
fn a_prog_branch_merged_by_merge_commit_holds_no_ticket() {
    let world = World::new("merge-commit-branch");
    let alpha = world.root.join("alpha");
    let current = text(
        &git_command(&alpha)
            .args(["branch", "--show-current"])
            .output()
            .expect("git")
            .stdout,
    );
    let current = current.trim().to_string();
    git(&alpha, &["update-ref", "refs/remotes/origin/main", "HEAD"]);

    // A fresh claim at main's tip holds its ticket.
    git(&alpha, &["branch", "prog/demo/D"]);
    assert_eq!(ids(&world.programme(&["frontier"]).stdout), ["B"]);

    // Main advances by a first-parent commit: the claim, now behind, still
    // holds it.
    commit_file(&alpha, "other.txt", "other\n", "unrelated");
    git(&alpha, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert_eq!(ids(&world.programme(&["frontier"]).stdout), ["B"]);

    // The branch gets one commit and lands by merge commit, with no claim
    // and no worktree: its ticket is ready.
    git(&alpha, &["checkout", "-q", "prog/demo/D"]);
    commit_file(&alpha, "work.txt", "done\n", "work");
    git(&alpha, &["checkout", "-q", &current]);
    git(
        &alpha,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "merge D",
            "prog/demo/D",
        ],
    );
    git(&alpha, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert_eq!(ids(&world.programme(&["frontier"]).stdout), ["B", "D"]);

    // Main advances past the merge: the branch, behind it, stays merged.
    commit_file(&alpha, "later.txt", "later\n", "later");
    git(&alpha, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert_eq!(ids(&world.programme(&["frontier"]).stdout), ["B", "D"]);

    // Only the remote-tracking ref is left: it is merged too.
    git(
        &alpha,
        &[
            "update-ref",
            "refs/remotes/origin/prog/demo/D",
            "refs/heads/prog/demo/D",
        ],
    );
    git(&alpha, &["branch", "-q", "-D", "prog/demo/D"]);
    assert_eq!(ids(&world.programme(&["frontier"]).stdout), ["B", "D"]);

    // With no origin default branch, nothing reads as merged: the branch
    // holds its ticket and stderr stays quiet.
    git(&alpha, &["update-ref", "-d", "refs/remotes/origin/main"]);
    let out = world.programme(&["frontier"]);
    assert_eq!(ids(&out.stdout), ["B"]);
    assert_eq!(text(&out.stderr), "");
}

/// Gives `<root>/alpha` a GitHub origin `o/r` and seeds main's CI cache for it.
fn seed_main_ci(world: &World, verdict: &str) {
    let remotes = git_command(&world.root.join("alpha"))
        .args(["remote"])
        .output()
        .expect("git remote");
    if text(&remotes.stdout).trim().is_empty() {
        git(
            &world.root.join("alpha"),
            &["remote", "add", "origin", "git@github.com:o/r.git"],
        );
    }
    let cache = world.state.join("orchestrator/main-ci");
    std::fs::set_permissions(&world.state, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    std::fs::create_dir_all(&cache).expect("cache dir");
    std::fs::write(
        cache.join("o__r.json"),
        format!("{{\"read_at_secs\":0,\"verdict\":{verdict}}}"),
    )
    .expect("cache file");
}

const RED: &str = r#"{"state":"red","since":"0123456789abcdef","jobs":["test (linux)","lint"]}"#;

fn alpha_list_line(world: &World) -> String {
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root, "--no-fetch"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    text(&out.stdout)
        .lines()
        .find(|line| line.contains("/alpha/"))
        .expect("alpha row")
        .to_string()
}

#[test]
fn list_says_main_red_from_the_cache_beside_the_row() {
    let world = World::new("list-red");
    seed_main_ci(&world, RED);
    let line = alpha_list_line(&world);
    assert!(
        line.ends_with("\tapproved  main red since 012345678: lint, test (linux)"),
        "{line}"
    );
    let root = world.root.to_str().expect("utf8");
    let out = world.greenlift(&["programme", "list", "--root", root, "--no-fetch", "--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    let alpha = rows
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row["path"].as_str().is_some_and(|p| p.contains("/alpha/")))
        })
        .expect("alpha");
    assert_eq!(
        alpha["main_ci"],
        serde_json::json!({"state": "red", "since": "012345678", "jobs": ["lint", "test (linux)"]})
    );
}

#[test]
fn list_marks_a_red_the_guard_called_stuck() {
    let world = World::new("list-stuck");
    seed_main_ci(&world, RED);
    let common = std::fs::canonicalize(world.root.join("alpha/.git")).expect("git dir");
    let key = greenlift_programme::programme::claim::repo_key(&common);
    let own = greenlift_programme::programme::drive::programme_dir(&world.state, &key, "demo");
    std::fs::create_dir_all(&own).expect("own dir");
    std::fs::write(own.join("main_red_stuck"), "alpha 012345678\n").expect("marker");
    let line = alpha_list_line(&world);
    assert!(
        line.ends_with("\tapproved  main red since 012345678 (stuck): lint, test (linux)"),
        "{line}"
    );
}

#[test]
fn list_is_silent_on_green_and_suspect_and_unread_without_a_cache() {
    let world = World::new("list-quiet");
    let line = alpha_list_line(&world);
    assert!(line.ends_with("\tapproved  main: unread"), "{line}");
    seed_main_ci(&world, r#"{"state":"green"}"#);
    assert!(alpha_list_line(&world).ends_with("\tapproved"));
    seed_main_ci(&world, r#"{"state":"suspect","jobs":[["lint","abc"]]}"#);
    assert!(alpha_list_line(&world).ends_with("\tapproved"));
}

#[cfg(unix)]
#[test]
fn every_line_of_a_reap_load_error_keeps_the_head() {
    let world = World::new("reap-heads");
    let missing = world.root.join("no\nsuch");
    let out = world.greenlift(&[
        "programme",
        "reap",
        "p",
        "--dir",
        missing.to_str().expect("utf8"),
    ]);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.lines().count() >= 2, "{stderr}");
    assert!(
        stderr
            .lines()
            .all(|line| line.starts_with("greenlift: reap p: ")),
        "{stderr}"
    );
}

#[cfg(unix)]
#[test]
fn an_ending_error_escapes_the_control_characters_it_quotes() {
    let world = World::new("reap-ending-escape");
    let missing = world.root.join("no\u{1b}[31msuch");
    let out = world.greenlift(&[
        "programme",
        "reap",
        "--all",
        "--root",
        missing.to_str().expect("utf8"),
    ]);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(!stderr.contains('\u{1b}'), "{stderr:?}");
    assert!(stderr.contains("no\\u{1b}[31msuch"), "{stderr:?}");
}
