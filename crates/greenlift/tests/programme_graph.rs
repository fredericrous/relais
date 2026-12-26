//! `greenlift programme graph --once`, through the real binary on a fixture
//! repository: the frame at three pane widths against golden files, no
//! escape bytes, the failure shape of a missing directory, and a closed
//! pipe. Every run pins the state and config directories to scratch values.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "# Demo\n\n## Destination\n\nShip it.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\nNone.\n\n## Not yet specified\n\nNone.\n\n## Out of scope\n\nNone.\n";

/// id, status, name, blockers.
const TICKETS: [(&str, &str, &str, &[&str]); 6] = [
    ("t01", "closed", "Chart the map", &[]),
    ("t02", "closed", "Claims and releases", &["t01"]),
    ("t03", "open", "Tick owns the loop", &["t02"]),
    ("t04", "open", "Session start hook", &["t02"]),
    (
        "t05",
        "open",
        "Pause one programme without stopping the others",
        &["t03", "t04"],
    ),
    ("t06", "open", "Kill switch", &["t01", "t05"]),
];

/// Three far closed tickets (f1 to f3, depth 0, more than one hop from open
/// work) and a closed ticket and an open one after them.
const FAR_TICKETS: [(&str, &str, &str, &[&str]); 6] = [
    ("f1", "closed", "Far one", &[]),
    ("f2", "closed", "Far two", &[]),
    ("f3", "closed", "Far three", &[]),
    ("g1", "closed", "Gate", &["f1", "f2", "f3"]),
    ("g2", "closed", "Gate after", &["g1"]),
    ("o1", "open", "Open work", &["g2"]),
];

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

fn ticket(status: &str, name: &str, blockers: &[&str]) -> String {
    let list: Vec<String> = blockers.iter().map(|b| format!("\"{b}\"")).collect();
    format!(
        "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"{status}\"\nblocked_by = [{}]\n+++\n# {name}\n\n## Question\n\nWhich?\n",
        list.join(", ")
    )
}

struct World {
    _scratch: TempDir,
    root: PathBuf,
}

impl World {
    fn new() -> Self {
        Self::with_tickets(&TICKETS)
    }

    fn with_tickets(tickets: &[(&str, &str, &str, &[&str])]) -> Self {
        let scratch = short_temp_dir("graph");
        let root = scratch.to_path_buf();
        for sub in ["state", "config"] {
            std::fs::create_dir_all(root.join(sub)).expect("scratch dir");
        }
        let repo = root.join("alpha");
        let dir = repo.join("docs/programmes/p");
        std::fs::create_dir_all(&dir).expect("programme dir");
        git(&repo, &["init", "-q"]);
        std::fs::write(dir.join("map.md"), MAP).expect("map");
        for (id, status, name, blockers) in tickets.iter().copied() {
            std::fs::write(dir.join(format!("{id}.md")), ticket(status, name, blockers))
                .expect("ticket");
        }
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        Self {
            _scratch: scratch,
            root,
        }
    }

    fn programme_dir(&self) -> PathBuf {
        self.root.join("alpha/docs/programmes/p")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_")
                || name.starts_with("CLAUDE")
                || name == "COLUMNS"
                || name == "LINES"
                || name == "NO_COLOR"
                || name == "LC_ALL"
                || name == "LC_CTYPE"
            {
                command.env_remove(&key);
            }
        }
        command
            .env("GREENLIFT_HERDR", "off")
            .env("GREENLIFT_STATE_DIR", self.root.join("state"))
            .env("GREENLIFT_CONFIG_DIR", self.root.join("config"))
            .env("LANG", "en_US.UTF-8")
            .env("TERM", "xterm-256color")
            .args(["programme", "graph"])
            .args(args);
        command
    }

    fn graph(&self, width: &str, height: &str) -> Output {
        let dir = self.programme_dir();
        self.command(&[
            dir.to_str().expect("utf8"),
            "--once",
            "--no-fetch",
            "--width",
            width,
            "--height",
            height,
        ])
        .output()
        .expect("greenlift runs")
    }
}

fn golden(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/programme_graph")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn the_frame_matches_the_golden_at_each_width() {
    let world = World::new();
    for (width, file) in [
        ("100", "100x12.txt"),
        ("60", "60x12.txt"),
        ("40", "40x12.txt"),
    ] {
        let out = world.graph(width, "12");
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), golden(file), "width {width}");
        assert!(
            !out.stdout.contains(&0x1b),
            "an escape byte at width {width}"
        );
    }
}

#[test]
fn once_draws_every_far_closed_ticket_and_never_folds() {
    let world = World::with_tickets(&FAR_TICKETS);
    let out = world.graph("200", "14");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let shown = text(&out.stdout);
    for id in ["f1", "f2", "f3", "g1", "g2", "o1"] {
        assert!(shown.contains(&format!(" {id} ")), "{id}: {shown}");
    }
    assert!(!shown.contains('‥'), "{shown}");
}

#[test]
fn a_live_frame_hides_far_closed_work_until_c_shows_it() {
    use greenlift_programme::programme::graph::{
        frame_scrolled, Draw, Folding, GlyphSet, GraphInput, GraphTicket, NodeState, Surface,
    };
    let tickets = FAR_TICKETS
        .iter()
        .map(|(id, status, name, blockers)| GraphTicket {
            id: (*id).to_string(),
            name: (*name).to_string(),
            state: if *status == "open" {
                NodeState::Ready
            } else {
                NodeState::Closed
            },
            blocked_by: blockers.iter().map(|b| (*b).to_string()).collect(),
        })
        .collect();
    let input = GraphInput {
        slug: "p".to_string(),
        paused: false,
        tickets,
    };
    let live = |fold| {
        let draw = Draw {
            scroll: None,
            surface: Surface::Live,
            fold,
            selected: None,
        };
        frame_scrolled(&input, 200, 14, GlyphSet::Unicode, draw)
            .expect("lays out")
            .frame
            .to_text()
    };
    let folded = live(Folding::On);
    assert!(folded.contains("hidden)"), "{folded}");
    assert!(!folded.contains(" f2 "), "{folded}");
    assert!(live(Folding::Off).contains(" f2 "));
}

#[test]
fn a_pane_below_the_minimum_prints_one_line() {
    let world = World::new();
    let out = world.graph("39", "12");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "map needs 40x6; pane is 39x12\n");
}

#[test]
fn the_ascii_frame_has_no_non_ascii_byte() {
    let world = World::new();
    let dir = world.programme_dir();
    let out = world
        .command(&[
            dir.to_str().expect("utf8"),
            "--once",
            "--ascii",
            "--no-fetch",
            "--width",
            "100",
            "--height",
            "12",
        ])
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(out.stdout.is_ascii(), "{}", text(&out.stdout));
}

#[test]
fn a_missing_directory_exits_one_with_the_cause_and_the_show_command() {
    let world = World::new();
    let missing = world.root.join("alpha/docs/programmes/nope");
    let shown = missing.to_str().expect("utf8");
    let out = world
        .command(&[shown, "--once", "--no-fetch"])
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("cannot read"), "{stderr}");
    assert!(
        stderr.contains(&format!("greenlift programme show {shown}")),
        "{stderr}"
    );
}

#[test]
fn width_without_a_terminal_is_accepted_even_without_once() {
    let world = World::new();
    let dir = world.programme_dir();
    let out = world
        .command(&[
            dir.to_str().expect("utf8"),
            "--no-fetch",
            "--width",
            "100",
            "--height",
            "12",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("greenlift runs");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), golden("100x12.txt"));
}

#[test]
fn a_reader_that_stops_after_one_line_leaves_exit_zero_and_no_stderr() {
    let world = World::new();
    let dir = world.programme_dir();
    let mut child = world
        .command(&[
            dir.to_str().expect("utf8"),
            "--once",
            "--no-fetch",
            "--width",
            "100",
            "--height",
            "12",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("greenlift starts");
    let stdout = child.stdout.take().expect("piped stdout");
    let mut first = String::new();
    BufReader::new(stdout)
        .read_line(&mut first)
        .expect("first line");
    assert!(first.starts_with("p "), "{first}");
    let out = child.wait_with_output().expect("greenlift ends");
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
}
