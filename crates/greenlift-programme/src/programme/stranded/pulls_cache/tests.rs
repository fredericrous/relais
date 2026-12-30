use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use greenlift_core::test_support::{temp_dir, TempDir};
use serde_json::{json, Value};

use super::*;
use crate::programme::reap::{Out, Runner};
use crate::programme::stranded::forge::{Forge, ForgeError};

/// Newest date of the first listing; `+02:00`, so text order would mislead.
const KEPT_AT: &str = "2026-03-10T12:00:00+02:00";
const OLD: &str = "2026-01-01T00:00:00Z";
const NEW: &str = "2026-03-11T00:00:00Z";

/// A Forgejo that answers each list page by its query.
#[derive(Default)]
struct Server {
    /// `state=all` pages in the default order.
    all: Vec<Vec<Value>>,
    open: Vec<Vec<Value>>,
    recent: Vec<Vec<Value>>,
    total: usize,
    asked: RefCell<Vec<String>>,
}

impl Runner for Server {
    fn run(&self, program: &str, args: &[&str], _: &Path, _: Duration) -> Result<Out, String> {
        let out = |code, stdout: String| {
            Ok(Out {
                code,
                stdout,
                stderr: String::new(),
            })
        };
        if program == "git" {
            return match args.first() {
                Some(&"remote") => out(0, "git@git.example.org:acme/widget.git".into()),
                _ => out(1, String::new()),
            };
        }
        let url = args.last().expect("url");
        let query = url.split_once("/pulls?").expect("a list").1;
        let (query, page) = query.split_once("&limit=50&page=").expect("paged");
        self.asked.borrow_mut().push(format!("{query} {page}"));
        let pages = match query {
            "state=all" => &self.all,
            "state=open" => &self.open,
            "state=all&sort=recentupdate" => &self.recent,
            other => return Err(format!("unexpected {other}")),
        };
        let index: usize = page.parse().expect("page");
        let Some(body) = pages.get(index - 1) else {
            return out(22, String::new());
        };
        let mut printed = Value::from(body.clone()).to_string();
        if args.contains(&"-w") {
            printed = format!("{printed}\n{}", self.total);
        }
        out(0, printed)
    }
}

fn pr(number: u64, state: &str, updated: &str) -> Value {
    let merged = state == "merged";
    let state = if state == "open" { "open" } else { "closed" };
    let mut pr = json!({
        "number": number, "state": state, "merged": merged, "draft": false,
        "title": "t", "mergeable": true, "html_url": format!("f/{number}"), "body": null,
        "head": {"ref": "x", "label": "x", "sha": "abc", "repo_id": 1},
        "base": {"repo_id": 1},
    });
    if !updated.is_empty() {
        pr["updated_at"] = updated.into();
    }
    pr
}

/// A full page: the entry `first`, then 49 closed ones from `from`.
fn full(first: Value, from: u64, updated: &str) -> Vec<Value> {
    std::iter::once(first)
        .chain((from..from + 49).map(|n| pr(n, "closed", updated)))
        .collect()
}

struct World {
    root: TempDir,
}

impl World {
    fn new() -> Self {
        Self {
            root: temp_dir("pulls-cache"),
        }
    }

    fn cache(&self) -> PathBuf {
        self.root.join("stranded-pulls")
    }

    fn file(&self) -> PathBuf {
        self.cache()
            .join("git.example.org")
            .join("acme")
            .join("widget.json")
    }

    fn read(&self) -> String {
        std::fs::read_to_string(self.file()).unwrap_or_default()
    }

    fn list(&self, server: &Server) -> (Result<Vec<PullRequest>, ForgeError>, Vec<String>) {
        let notes = RefCell::new(Vec::new());
        let netrc = self.root.join("netrc");
        let forge = Forge::open(server, &self.root, &netrc).expect("forge");
        let listed = forge.pull_requests(&self.cache(), &|note| {
            notes.borrow_mut().push(note.to_string());
        });
        (listed, notes.into_inner())
    }

    /// A first listing: #1 closed, #2 open, the newest at [`KEPT_AT`].
    fn seeded() -> Self {
        let world = Self::new();
        let server = Server {
            all: vec![vec![pr(2, "open", KEPT_AT), pr(1, "closed", OLD)]],
            ..Server::default()
        };
        let (listed, notes) = world.list(&server);
        assert_eq!(listed.expect("listed").len(), 2);
        assert_eq!(notes, Vec::<String>::new());
        world
    }
}

fn states(listed: &[PullRequest]) -> Vec<(u64, PrState)> {
    listed.iter().map(|pr| (pr.number, pr.state)).collect()
}

fn asked(server: &Server) -> Vec<String> {
    server.asked.borrow().clone()
}

#[test]
fn a_kept_file_asks_the_open_pages_and_one_recent_page() {
    let world = World::seeded();
    assert!(!world.read().contains("f/2"), "an open one is never kept");
    let server = Server {
        open: vec![vec![pr(2, "open", KEPT_AT)]],
        recent: vec![full(pr(2, "open", KEPT_AT), 100, OLD)],
        total: 51,
        ..Server::default()
    };
    let (listed, notes) = world.list(&server);
    let listed = listed.expect("listed");
    assert_eq!(listed.len(), 51);
    assert!(states(&listed).contains(&(1, PrState::Closed)));
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(
        asked(&server),
        ["state=open 1", "state=all&sort=recentupdate 1"]
    );
}

#[test]
fn a_short_listing_stores_a_newly_merged_one_once_and_advances_the_date() {
    let world = World::seeded();
    let server = Server {
        open: vec![vec![]],
        recent: vec![vec![pr(2, "merged", NEW), pr(1, "closed", OLD)]],
        total: 2,
        ..Server::default()
    };
    let (listed, _) = world.list(&server);
    let merged = [(1, PrState::Closed), (2, PrState::Merged)];
    assert_eq!(states(&listed.expect("listed")), merged);
    let kept = load(&world.file()).expect("load").expect("file");
    assert_eq!(states(&kept.pulls), merged);
    let newest = DateTime::parse_from_rfc3339(NEW).expect("date");
    assert_eq!(kept.updated_at, newest);
}

#[test]
fn a_recent_page_newer_than_the_limit_asks_the_next_one() {
    let world = World::seeded();
    let server = Server {
        open: vec![vec![]],
        recent: vec![
            full(pr(2, "closed", NEW), 100, NEW),
            vec![pr(1, "closed", OLD)],
        ],
        total: 51,
        ..Server::default()
    };
    let (listed, _) = world.list(&server);
    assert_eq!(listed.expect("listed").len(), 51);
    assert_eq!(asked(&server).len(), 3, "{:?}", asked(&server));
}

#[test]
fn only_an_entry_more_than_an_hour_before_the_kept_date_ends_the_reading() {
    // The kept date is 10:00Z; these are 59 and 61 minutes before it.
    for (at, pages) in [
        ("2026-03-10T04:01:00-05:00", 2),
        ("2026-03-10T03:59:00-05:00", 1),
    ] {
        let world = World::seeded();
        let server = Server {
            open: vec![vec![]],
            recent: vec![full(pr(2, "closed", at), 100, NEW), vec![]],
            total: 51,
            ..Server::default()
        };
        world.list(&server).0.expect("listed");
        let recent = asked(&server).len() - 1;
        assert_eq!(recent, pages, "{at}: {:?}", asked(&server));
    }
}

#[test]
fn a_corrupt_file_is_named_and_every_page_read() {
    let world = World::seeded();
    std::fs::write(world.file(), "not json").expect("corrupt");
    let server = Server {
        all: vec![vec![pr(1, "closed", OLD)]],
        ..Server::default()
    };
    let (listed, notes) = world.list(&server);
    assert_eq!(listed.expect("listed").len(), 1);
    assert_eq!(asked(&server), ["state=all 1"]);
    assert_eq!(notes.len(), 1, "{notes:?}");
    let start = format!("pull request cache {}: ", world.file().display());
    assert!(notes[0].starts_with(&start), "{notes:?}");
    assert!(notes[0].ends_with("; reading every page"), "{notes:?}");
    assert!(load(&world.file()).expect("replaced").is_some());
}

#[test]
fn a_failed_page_is_an_error_and_leaves_the_file() {
    let world = World::seeded();
    let before = world.read();
    let server = Server {
        open: vec![vec![]],
        ..Server::default()
    };
    let (listed, _) = world.list(&server);
    assert!(matches!(listed, Err(ForgeError::Run { .. })), "{listed:?}");
    assert_eq!(world.read(), before);
}

#[test]
fn a_cache_that_cannot_be_written_is_named_and_the_listing_stands() {
    let world = World::new();
    std::fs::write(world.cache(), "a file, not a directory").expect("block");
    let server = Server {
        all: vec![vec![pr(1, "closed", OLD)]],
        ..Server::default()
    };
    let (listed, notes) = world.list(&server);
    assert_eq!(listed.expect("listed").len(), 1);
    let last = notes.last().expect("a note");
    let follows = "; the next pass reads every page again";
    assert!(last.ends_with(follows), "{notes:?}");
}

#[test]
fn an_undated_entry_reads_every_page_and_keeps_nothing() {
    let all = vec![vec![pr(3, "closed", ""), pr(1, "closed", OLD)]];

    let world = World::new();
    let server = Server {
        all: all.clone(),
        ..Server::default()
    };
    assert_eq!(world.list(&server).0.expect("listed").len(), 2);
    assert!(!world.file().exists());

    let world = World::seeded();
    let before = world.read();
    let server = Server {
        all,
        open: vec![vec![]],
        recent: vec![vec![pr(3, "closed", "yesterday")]],
        total: 2,
        ..Server::default()
    };
    assert_eq!(world.list(&server).0.expect("listed").len(), 2);
    let last = asked(&server).pop();
    assert_eq!(last.as_deref(), Some("state=all 1"));
    assert_eq!(world.read(), before);
}

#[test]
fn a_count_the_server_does_not_hold_reads_every_page_and_replaces_the_file() {
    let world = World::seeded();
    let server = Server {
        all: vec![vec![pr(2, "merged", NEW)]],
        open: vec![vec![]],
        recent: vec![vec![pr(2, "merged", NEW)]],
        total: 1,
        ..Server::default()
    };
    let (listed, notes) = world.list(&server);
    assert_eq!(states(&listed.expect("listed")), [(2, PrState::Merged)]);
    let expected = format!(
        "pull request cache {}: 2 held, 1 on the server; reading every page",
        world.file().display()
    );
    assert_eq!(notes, [expected]);
    let kept = load(&world.file()).expect("load").expect("file");
    assert_eq!(states(&kept.pulls), [(2, PrState::Merged)]);
}

#[test]
fn one_number_on_two_pages_of_a_full_listing_is_listed_once() {
    let world = World::new();
    let server = Server {
        all: vec![
            full(pr(1, "open", OLD), 100, OLD),
            vec![pr(1, "merged", NEW)],
        ],
        ..Server::default()
    };
    let listed = world.list(&server).0.expect("listed");
    assert_eq!(listed.len(), 50);
    let mut ones = states(&listed);
    ones.retain(|(number, _)| *number == 1);
    assert_eq!(ones, [(1, PrState::Merged)]);
}

#[cfg(unix)]
#[test]
fn the_stored_file_and_its_directories_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::seeded();
    let mode = |path: PathBuf| {
        let metadata = std::fs::metadata(path).expect("there");
        metadata.permissions().mode() & 0o777
    };
    assert_eq!(mode(world.file()), 0o600);
    for dir in ["", "git.example.org", "git.example.org/acme"] {
        assert_eq!(mode(world.cache().join(dir)), 0o700, "{dir}");
    }
}

#[test]
fn a_later_read_wins_over_a_kept_entry() {
    let world = World::seeded();
    let server = Server {
        open: vec![vec![pr(1, "open", NEW)]],
        recent: vec![vec![pr(2, "merged", NEW), pr(1, "open", NEW)]],
        total: 2,
        ..Server::default()
    };
    let (listed, notes) = world.list(&server);
    let read = [(1, PrState::Open), (2, PrState::Merged)];
    assert_eq!(states(&listed.expect("listed")), read);
    assert_eq!(notes, Vec::<String>::new());
    let kept = load(&world.file()).expect("load").expect("file");
    assert_eq!(states(&kept.pulls), [(2, PrState::Merged)]);
}

#[test]
fn another_versions_file_is_named_and_every_page_read() {
    let world = World::seeded();
    let mut document: Value = serde_json::from_str(&world.read()).expect("json");
    document["version"] = 0.into();
    std::fs::write(world.file(), document.to_string()).expect("write");
    let server = Server {
        all: vec![vec![pr(1, "closed", OLD)]],
        ..Server::default()
    };
    let (_, notes) = world.list(&server);
    assert_eq!(asked(&server), ["state=all 1"]);
    let expected = format!(
        "pull request cache {}: version 0 is not 1; reading every page",
        world.file().display()
    );
    assert_eq!(notes, [expected]);
}

#[test]
fn a_file_that_cannot_be_replaced_is_kept_and_named() {
    let world = World::new();
    // Neither a read nor a rename takes a directory for the file.
    std::fs::create_dir_all(world.file().join("in-the-way")).expect("dir");
    let server = Server {
        all: vec![vec![pr(1, "closed", OLD)]],
        ..Server::default()
    };
    let (listed, notes) = world.list(&server);
    assert_eq!(listed.expect("listed").len(), 1);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[0].ends_with("; reading every page"), "{notes:?}");
    assert!(
        notes[1].ends_with("; the earlier file is kept"),
        "{notes:?}"
    );
}

/// The fields version 1 stores: another set is another version.
#[test]
fn version_1_stores_these_fields() {
    let document: Value = serde_json::from_str(&World::seeded().read()).expect("json");
    assert_eq!(document["version"], 1);
    let kept = document["pulls"][0].as_object().expect("a pull request");
    let mut fields: Vec<&str> = kept.keys().map(String::as_str).collect();
    fields.sort_unstable();
    let stored = [
        "base_branch",
        "body",
        "conflicting",
        "cross_repository",
        "draft",
        "head_branch",
        "head_repo",
        "head_sha",
        "number",
        "state",
        "url",
    ];
    assert_eq!(fields, stored);
}
