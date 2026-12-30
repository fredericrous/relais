//! `greenlift programme bump|unbump|bumps` (f205) through the real binary, on
//! a scratch `GREENLIFT_STATE_DIR` and scratch repositories.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "+++
status = \"approved\"
approved = \"2026-12-01\"
+++
# Demo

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

fn ticket(status: &str, blocked_by: &str, name: &str) -> String {
    let resolution = if status == "closed" {
        "\n## Resolution\n\ngist: done\n"
    } else {
        ""
    };
    format!(
        "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"{status}\"\nblocked_by = [{blocked_by}]\n+++\n# {name}\n\n## Question\n\nWhich?\n{resolution}"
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
    /// `<root>/alpha` holds the programme `p`: t1 open, t2 closed, t3 open
    /// and blocked by t1.
    fn new(tag: &str) -> Self {
        let scratch = short_temp_dir(&format!("bump-{tag}"));
        let root = scratch.to_path_buf();
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let repo = root.join("alpha");
        let dir = repo.join("docs/programmes/p");
        std::fs::create_dir_all(&dir).expect("programme dir");
        std::fs::write(dir.join("map.md"), MAP).expect("map");
        for (id, status, blocked) in [
            ("t1", "open", ""),
            ("t2", "closed", ""),
            ("t3", "open", "\"t1\""),
        ] {
            std::fs::write(dir.join(format!("{id}.md")), ticket(status, blocked, id))
                .expect("ticket");
        }
        git(&repo, &["init", "-q"]);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        Self {
            _scratch: scratch,
            root,
            state,
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_") || name == "CLAUDE_CODE_SESSION_ID" {
                command.env_remove(&key);
            }
        }
        command
            .env("GREENLIFT_HERDR", "off")
            .env("GREENLIFT_STATE_DIR", &self.state)
            .arg("programme")
            .args(args)
            .output()
            .expect("greenlift runs")
    }

    fn with_root(&self, verb: &str, rest: &[&str]) -> Output {
        let mut args = vec![verb];
        args.extend_from_slice(rest);
        args.extend(["--root", self.root.to_str().expect("utf8")]);
        self.run(&args)
    }

    fn events(&self) -> String {
        std::fs::read_to_string(self.state.join("orchestrator/events.jsonl")).unwrap_or_default()
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_bump_queues_journals_and_keeps_its_place_on_a_repeat() {
    let world = World::new("queue");
    let out = world.with_root("bump", &["alpha:p/t1", "--why", "t1 unblocks five"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "bumped alpha:p/t1 (position 1, by person)\n"
    );
    let events = world.events();
    assert!(events.contains("\"kind\":\"ticket_bumped\""), "{events}");
    assert!(events.contains("\"by\":\"person\"") && events.contains("t1 unblocks five"));
    let again = world.with_root("bump", &["alpha:p/t1", "--why", "again", "--by", "agent:x"]);
    assert_eq!(again.status.code(), Some(0));
    assert_eq!(text(&again.stdout), "already queued at position 1\n");
    assert_eq!(world.events().matches("ticket_bumped").count(), 1);
}

#[test]
fn a_bump_by_a_session_is_journalled_as_that_agent() {
    let world = World::new("agent");
    let mut command = Command::new(BIN);
    let out = command
        .env("GREENLIFT_STATE_DIR", &world.state)
        .env("CLAUDE_CODE_SESSION_ID", "831245e6-5e0d-42a2")
        .args(["programme", "bump", "alpha:p/t1", "--why", "w", "--root"])
        .arg(&world.root)
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains("by agent:831245e6)"),
        "{}",
        text(&out.stdout)
    );
    assert!(world.events().contains("agent:831245e6-5e0d-42a2"));
}

#[test]
fn bump_refusals_have_their_exit_codes_and_a_next_step() {
    let world = World::new("refuse");
    let no_why = world.with_root("bump", &["alpha:p/t1"]);
    assert_eq!(no_why.status.code(), Some(2));
    assert!(
        text(&no_why.stderr).contains("--why"),
        "{}",
        text(&no_why.stderr)
    );
    let blank = world.with_root("bump", &["alpha:p/t1", "--why", "  "]);
    assert_eq!(blank.status.code(), Some(2));
    let malformed = world.with_root("bump", &["alpha-p-t1", "--why", "w"]);
    assert_eq!(malformed.status.code(), Some(2));
    let unknown = world.with_root("bump", &["alpha:p/t9", "--why", "w"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(
        text(&unknown.stderr).contains("greenlift programme frontier alpha:p"),
        "{}",
        text(&unknown.stderr)
    );
    let closed = world.with_root("bump", &["alpha:p/t2", "--why", "w"]);
    assert_eq!(closed.status.code(), Some(1));
    assert!(
        text(&closed.stderr).contains("closed"),
        "{}",
        text(&closed.stderr)
    );
    let no_map = world.with_root("bump", &["alpha:nope/t1", "--why", "w"]);
    assert_eq!(no_map.status.code(), Some(1));
    assert_eq!(world.events(), "", "a refusal journals nothing");
}

#[test]
fn a_blocked_ticket_is_queued_with_a_warning_naming_its_blocker() {
    let world = World::new("blocked");
    let out = world.with_root("bump", &["alpha:p/t3", "--why", "after t1"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("blocked by t1"),
        "{}",
        text(&out.stderr)
    );
    let listed = world.with_root("bumps", &[]);
    assert!(
        text(&listed.stdout).contains("blocked"),
        "{}",
        text(&listed.stdout)
    );
}

#[test]
fn bumps_lists_the_queue_and_unbump_takes_an_entry_off() {
    let world = World::new("list");
    let empty = world.with_root("bumps", &[]);
    assert_eq!(text(&empty.stdout), "no bumps queued\n");
    world.with_root("bump", &["alpha:p/t3", "--why", "second in line"]);
    world.with_root("bump", &["alpha:p/t1", "--why", "x".repeat(300).as_str()]);
    let listed = world.with_root("bumps", &[]);
    assert_eq!(listed.status.code(), Some(0));
    let rows = text(&listed.stdout);
    let lines: Vec<&str> = rows.lines().collect();
    assert_eq!(lines.len(), 3, "two rows and the ready one's wait: {rows}");
    assert_eq!(
        lines[2], "  waits: no drive pass has judged it yet",
        "{rows}"
    );
    assert!(lines[0].starts_with("1\talpha:p/t3\tperson\t"), "{rows}");
    assert!(
        lines[1].starts_with("2\talpha:p/t1\t") && lines[1].contains("\tready\t"),
        "{rows}"
    );
    assert!(
        lines[1].chars().count() <= 80,
        "{} columns: {rows}",
        lines[1].chars().count()
    );
    let json = world.with_root("bumps", &["--json"]);
    let parsed: serde_json::Value = serde_json::from_slice(&json.stdout).expect("json");
    assert_eq!(parsed[1]["state"], "ready");
    assert_eq!(parsed[1]["why"].as_str().map(str::len), Some(300));
    let frontier = world.run(&[
        "frontier",
        world
            .root
            .join("alpha/docs/programmes/p")
            .to_str()
            .expect("utf8"),
        "--no-fetch",
    ]);
    assert!(
        text(&frontier.stdout).contains("[bumped] "),
        "{}",
        text(&frontier.stdout)
    );
    let gone = world.run(&["unbump", "alpha:p/t3"]);
    assert_eq!(gone.status.code(), Some(0), "{}", text(&gone.stderr));
    assert!(world.events().contains("ticket_unbumped"));
    let again = world.run(&["unbump", "alpha:p/t3"]);
    assert_eq!(again.status.code(), Some(1));
    assert!(
        text(&again.stderr).contains("not queued: alpha:p/t3; see greenlift programme bumps"),
        "{}",
        text(&again.stderr)
    );
}

/// Writes the wait a drive pass would have kept for the bump of
/// `alpha:p/t1`, judged `ago_ms` before now.
fn keep_wait(world: &World, detail: &str, ago_ms: u64) {
    keep_reason(world, Some("worktree_budget"), detail, ago_ms);
}

fn keep_reason(world: &World, reason: Option<&str>, detail: &str, ago_ms: u64) {
    let entry = greenlift_programme::programme::bumps::Bumps::in_state_dir(&world.state)
        .list()
        .expect("queue")
        .remove(0);
    let judged = u64::try_from(chrono::Utc::now().timestamp_millis()).expect("after 1970") - ago_ms;
    let wait = serde_json::json!({
        "ticket": entry.ticket, "at_ms": entry.at_ms, "reason": reason,
        "detail": detail, "judged_ms": judged, "since_ms": judged,
        "refused_since_ms": judged, "journalled": ["worktree_budget"], "paged": false,
    });
    let dir = world.state.join("programme-bumps/waits");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("alpha%3Ap%2Ft1.json"), wait.to_string()).expect("wait");
}

/// The `waits:` line of `bumps`, at most 80 columns, and the JSON `waits`.
fn waits_of(world: &World) -> (String, serde_json::Value) {
    let listed = world.with_root("bumps", &[]);
    assert_eq!(listed.status.code(), Some(0), "{}", text(&listed.stderr));
    let line = text(&listed.stdout)
        .lines()
        .find(|line| line.starts_with("  waits: "))
        .unwrap_or_default()
        .to_string();
    assert!(line.chars().count() <= 80, "{line}");
    let json = world.with_root("bumps", &["--json"]);
    let rows: serde_json::Value = serde_json::from_slice(&json.stdout).expect("json");
    (line, rows[0]["waits"].clone())
}

/// A world with `t1` bumped.
fn bumped_world(tag: &str) -> World {
    let world = World::new(tag);
    let out = world.with_root("bump", &["alpha:p/t1", "--why", "first"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    world
}

fn rewrite(world: &World, file: &str, from: &str, to: &str) {
    let repo = world.root.join("alpha");
    let path = repo.join("docs/programmes/p").join(file);
    let old = std::fs::read_to_string(&path).expect("read");
    assert!(old.contains(from), "{old}");
    std::fs::write(&path, old.replacen(from, to, 1)).expect("write");
    git(&repo, &["commit", "-q", "-a", "-m", "change"]);
}

#[test]
fn bumps_says_why_a_ready_ticket_waits() {
    let world = bumped_world("waits");
    let (line, waits) = waits_of(&world);
    assert_eq!(line, "  waits: no drive pass has judged it yet");
    assert_eq!(waits["reason"], "unjudged");
    assert!(waits["since_ms"].is_null() && waits["judged_ms"].is_null());

    keep_wait(&world, "worktree budget (alpha allows 0)", 1_000);
    let (line, waits) = waits_of(&world);
    assert_eq!(line, "  waits: worktree budget (alpha allows 0)");
    assert_eq!(waits["reason"], "worktree_budget");
    assert_eq!(waits["detail"], "worktree budget (alpha allows 0)");
    assert!(waits["since_ms"].is_u64() && waits["judged_ms"].is_u64());

    keep_wait(&world, &"x".repeat(200), 1_000);
    assert!(waits_of(&world).0.ends_with("..."));

    keep_wait(&world, "worktree budget (alpha allows 0)", 2 * 3600 * 1000);
    let (line, waits) = waits_of(&world);
    assert_eq!(line, "  waits: no drive pass has judged it for 2h");
    assert_eq!(waits["reason"], "unjudged");

    // The last pass found it blocked, and it is ready since.
    keep_reason(&world, None, "", 1_000);
    let (line, waits) = waits_of(&world);
    assert_eq!(
        line,
        "  waits: ready since the last drive pass; the next one judges it"
    );
    assert_eq!(waits["reason"], "unjudged");

    // The stop that cut the last pass is no longer in force.
    keep_reason(&world, Some("stopped"), "orchestrator stopped", 1_000);
    let (line, waits) = waits_of(&world);
    assert_eq!(
        line,
        "  waits: the stop was lifted; the next drive pass judges it"
    );
    assert_eq!(waits["reason"], "unjudged");
}

#[test]
fn bumps_says_what_stops_the_passes_now_over_a_recorded_wait() {
    let world = bumped_world("held");
    keep_wait(&world, "worktree budget (alpha allows 0)", 1_000);
    rewrite(
        &world,
        "t1.md",
        "blocked_by = []",
        "blocked_by = []\ndue = \"2099-01-01\"",
    );
    let (line, waits) = waits_of(&world);
    assert_eq!(line, "  waits: due 2099-01-01");
    assert_eq!(waits["reason"], "due_later");

    rewrite(
        &world,
        "map.md",
        "approved = \"2026-12-01\"",
        "approved = \"2026-12-01\"\npause = { reason = \"gate\", until = \"2099-01-01\" }",
    );
    let (line, waits) = waits_of(&world);
    assert_eq!(line, "  waits: paused until 2099-01-01: gate");
    assert_eq!(waits["reason"], "paused");

    let stop = greenlift_programme::programme::orchestrator::ceiling_stop(
        2,
        1,
        "2026-12-26T00:00:00Z".into(),
        "2026-12-26".into(),
    );
    greenlift_programme::programme::orchestrator::write_stop(&world.state, &stop).expect("stop");
    let (line, waits) = waits_of(&world);
    assert_eq!(
        line,
        "  waits: orchestrator stopped; greenlift orchestrator start"
    );
    assert_eq!(waits["reason"], "stopped");
}

#[test]
fn bumps_shows_no_wait_under_a_blocked_row_and_warns_on_a_garbled_one() {
    let world = World::new("garbled");
    world.with_root("bump", &["alpha:p/t3", "--why", "after t1"]);
    let (line, waits) = waits_of(&world);
    assert_eq!((line.as_str(), waits.is_null()), ("", true));

    let world = bumped_world("garbled-ready");
    let dir = world.state.join("programme-bumps/waits");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("alpha%3Ap%2Ft1.json"), "{not json").expect("garble");
    assert_eq!(
        waits_of(&world).0,
        "  waits: its wait file cannot be read; the next drive pass rewrites it"
    );
    let listed = world.with_root("bumps", &[]);
    assert_eq!(listed.status.code(), Some(0));
    assert!(
        text(&listed.stderr).contains("bump wait unread"),
        "{}",
        text(&listed.stderr)
    );
}

#[test]
fn a_ticket_a_branch_works_reads_in_flight_and_its_bump_says_it_stays_queued() {
    let world = World::new("flight");
    let repo = world.root.join("alpha");
    git(&repo, &["branch", "prog/p/t1"]);
    let out = world.with_root("bump", &["alpha:p/t1", "--why", "again"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("in flight; the bump stays queued"),
        "{}",
        text(&out.stderr)
    );
    let listed = world.with_root("bumps", &["--json"]);
    let parsed: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    assert_eq!(parsed[0]["state"], "in-flight");
    let help = world.run(&["bumps", "--help"]);
    let said = text(&help.stdout);
    assert!(
        said.contains("in-flight") && said.contains("leaves the queue"),
        "{said}"
    );
}
