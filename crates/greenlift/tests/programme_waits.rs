//! `waits_on` through the real binary: `programme waits refresh`, what
//! `frontier` says of a waiting ticket, and a drive pass. `gh` and `claude`
//! are shims on `PATH`; every run uses scratch directories.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");

const MAP: &str = "+++\nstatus = \"approved\"\napproved = \"2026-12-06\"\n+++\n# Demo\n\n## Destination\n\nShip it.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\nNone.\n\n## Not yet specified\n\nNone.\n\n## Out of scope\n\nNone.\n";

const CONDITION: &str = "github-release:o/r>=2.0";

struct World {
    _scratch: TempDir,
    root: PathBuf,
}

impl World {
    /// `<root>/alpha` holds the programme `p` with one open ticket, `t1`,
    /// whose `waits_on` is `waits`.
    fn new(tag: &str, waits: &str) -> Self {
        let scratch = short_temp_dir(&format!("waits-{tag}"));
        let root = scratch.to_path_buf();
        for sub in ["state", "config", "slots", "bin", "alpha/docs/programmes/p"] {
            std::fs::create_dir_all(root.join(sub)).expect("scratch dir");
        }
        std::fs::set_permissions(root.join("slots"), std::fs::Permissions::from_mode(0o700))
            .expect("slot dir mode");
        let world = Self {
            _scratch: scratch,
            root,
        };
        std::fs::write(world.map_dir().join("map.md"), MAP).expect("map");
        let ticket = format!(
            "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = []\nwaits_on = [{waits}]\n+++\n# One\n\n## Question\n\nWhich?\n"
        );
        std::fs::write(world.map_dir().join("t1.md"), ticket).expect("ticket");
        world.git(&["init", "-q", "-b", "main"]);
        world.git(&["add", "."]);
        world.git(&["commit", "-q", "-m", "init"]);
        // The drive reads the map from origin: a checkout alone is local work.
        let origin = world.root.join("origin.git");
        let alpha = world.root.join("alpha");
        world.git(&[
            "clone",
            "-q",
            "--bare",
            alpha.to_str().expect("utf8"),
            origin.to_str().expect("utf8"),
        ]);
        world.git(&["remote", "add", "origin", origin.to_str().expect("utf8")]);
        world.git(&["fetch", "-q", "origin"]);
        world.git(&["remote", "set-head", "origin", "main"]);
        world.shim("claude", "exit 0");
        world.releases("v1.0");
        world
    }

    /// Adds the open ticket `t2`, blocked by `t1`, and publishes it.
    fn add_dependent(&self) {
        let ticket = "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = [\"t1\"]\n+++\n# Two\n\n## Question\n\nAfter?\n";
        std::fs::write(self.map_dir().join("t2.md"), ticket).expect("ticket");
        self.git(&["add", "."]);
        self.git(&["commit", "-q", "-m", "t2"]);
        self.git(&["push", "-q", "origin", "main"]);
    }

    /// Drops the map's front matter, so that hands drive it, and publishes it.
    fn hand_driven(&self) {
        let path = self.map_dir().join("map.md");
        let map = std::fs::read_to_string(&path).expect("map");
        let body = map.splitn(3, "+++\n").nth(2).expect("front matter");
        std::fs::write(&path, body).expect("map");
        self.git(&["add", "."]);
        self.git(&["commit", "-q", "-m", "hand"]);
        self.git(&["push", "-q", "origin", "main"]);
    }

    fn git(&self, args: &[&str]) {
        let out = git_command(&self.root.join("alpha"))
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
        assert!(out.status.success(), "git {args:?}");
    }

    fn shim(&self, name: &str, script: &str) {
        let path = self.root.join("bin").join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("shim");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }

    /// `gh` lists the one release `tag`.
    fn releases(&self, tag: &str) {
        self.shim(
            "gh",
            &format!("echo \"$@\" >> \"$0.argv\"\necho '[{{\"tag_name\":\"{tag}\"}}]'"),
        );
    }

    fn map_dir(&self) -> PathBuf {
        self.root.join("alpha/docs/programmes/p")
    }

    fn asked(&self) -> usize {
        std::fs::read_to_string(self.root.join("bin/gh.argv"))
            .map_or(0, |asked| asked.lines().count())
    }

    /// The cached answers' files.
    fn cached(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.root.join("state/programme/waits")).map_or_else(
            |_| Vec::new(),
            |files| {
                files
                    .flatten()
                    .map(|file| file.path())
                    .filter(|path| path.extension().is_some_and(|x| x == "json"))
                    .collect()
            },
        )
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("greenlift runs")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GREENLIFT_") || name.starts_with("CLAUDE") {
                command.env_remove(&key);
            }
        }
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        command
            .arg("programme")
            .args(args)
            .current_dir(self.root.join("alpha"))
            .env("PATH", path)
            .env("GREENLIFT_HERDR", "off")
            .env_remove("KATE")
            .env("GREENLIFT_STATE_DIR", self.root.join("state"))
            .env("GREENLIFT_CONFIG_DIR", self.root.join("config"))
            .env("GREENLIFT_PROGRAMME_ROOT", &self.root)
            .env("GREENLIFT_DISK_FLOOR_GIB", "1")
            .env("GREENGATE_HOST_SLOTS", "4")
            .env("GREENHARNESS_SLOT_DIR", self.root.join("slots"));
        command
    }

    fn drive(&self, extra: &[&str]) -> Output {
        let dir = self.map_dir();
        let mut args = vec!["drive", "p", "--dir", dir.to_str().expect("utf8")];
        args.extend_from_slice(extra);
        self.run(&args)
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn quoted() -> String {
    format!("\"{CONDITION}\"")
}

#[test]
fn a_refresh_exits_zero_on_answers_and_one_on_an_unknown() {
    let world = World::new("refresh", &quoted());
    let dir = world.map_dir();
    let dir = dir.to_str().expect("utf8");
    let done = world.run(&["waits", "refresh", dir]);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done.stderr));
    assert_eq!(text(&done.stdout), format!("{CONDITION}\tunmet\tv1.0\n"));
    assert!(text(&done.stderr).contains("0 met, 1 unmet, 0 unknown"));
    world.shim("gh", "echo 'gh: offline' >&2; exit 1");
    let done = world.run(&["waits", "refresh", "--all"]);
    assert_eq!(done.status.code(), Some(1), "{}", text(&done.stderr));
    assert_eq!(text(&done.stdout), format!("{CONDITION}\tunknown\t\n"));
    assert!(text(&done.stderr).contains("gh: offline"));
    let none = World::new("refresh-none", "");
    let done = none.run(&["waits", "refresh", "--all"]);
    assert_eq!(done.status.code(), Some(0));
    assert_eq!(text(&done.stdout), "");
    assert!(text(&done.stderr).contains("no open ticket waits"));
    assert_eq!(none.run(&["waits", "refresh"]).status.code(), Some(2));
}

#[test]
fn frontier_says_why_a_ticket_waits_and_how_to_refresh() {
    let world = World::new("frontier", &quoted());
    let dir = world.map_dir();
    let dir = dir.to_str().expect("utf8");
    let listed = world.run(&["frontier", dir]);
    assert_eq!(text(&listed.stdout), "");
    let said = text(&listed.stderr);
    assert!(said.contains(&format!("t1 waits on {CONDITION}: not checked yet")));
    assert!(said.contains("1 waiting"), "{said}");
    assert!(said.contains("next: greenlift programme waits refresh"));
    assert_eq!(world.asked(), 0, "frontier reads no forge");
    let shown = world.run(&["show", dir, "--json"]);
    let shown: serde_json::Value = serde_json::from_slice(&shown.stdout).expect("json");
    assert_eq!(shown["counts"]["waiting"], 1);
    assert_eq!(shown["waiting"][0]["waits_on"][0]["state"], "not_checked");
}

#[test]
fn a_drive_pass_refreshes_before_the_frontier_and_says_what_still_waits() {
    let world = World::new("drive", &quoted());
    let line = format!("t1 waits on {CONDITION}: ");
    let dry = world.drive(&["--dry-run"]);
    let said = text(&dry.stdout);
    assert!(said.contains(&format!("{line}not checked yet")), "{said}");
    assert_eq!((world.asked(), world.cached().len()), (0, 0));

    let pass = world.drive(&[]);
    let said = text(&pass.stdout);
    assert!(said.contains(&format!("{line}latest v1.0")), "{said}");
    assert!(said.contains("; 1 waiting on an outside release"), "{said}");
    // Every open ticket waits: nothing for a drained run to judge.
    assert!(!said.contains("drained"), "{said}");
    assert!(said.contains("idle: "), "{said}");

    // A stale answer is read again before the frontier is, so the released
    // ticket starts in this same pass.
    let entry = world.cached().pop().expect("cached");
    let mut held: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&entry).expect("entry")).expect("json");
    held["checked_unix"] = 0.into();
    std::fs::write(&entry, held.to_string()).expect("stale");
    world.releases("v2.0");
    let pass = world.drive(&[]);
    let said = text(&pass.stdout);
    assert!(said.contains("1 launched"), "{said} {}", text(&pass.stderr));
    assert!(!said.contains(&line), "{said}");
}

#[test]
fn a_ticket_blocked_behind_a_wait_starts_no_drained_run() {
    let world = World::new("chain", &quoted());
    world.add_dependent();
    let pass = world.drive(&[]);
    let said = text(&pass.stdout);
    assert!(
        said.contains(&format!("t1 waits on {CONDITION}: ")),
        "{said}"
    );
    assert!(said.contains("; 1 waiting on an outside release"), "{said}");
    assert!(
        said.contains("t2 is blocked behind t1, which waits on an outside release"),
        "{said}"
    );
    assert!(!said.contains("drained"), "{said}");
}

#[test]
fn a_refresh_names_a_malformed_entry_and_fails() {
    let world = World::new("invalid", "\"github-release:o/r~2.0\"");
    let dir = world.map_dir();
    let done = world.run(&["waits", "refresh", dir.to_str().expect("utf8")]);
    assert_eq!(done.status.code(), Some(1), "{}", text(&done.stderr));
    let said = text(&done.stderr);
    assert!(
        said.contains("t1: waits_on entry `github-release:o/r~2.0` is not a condition"),
        "{said}"
    );
    assert!(said.contains("see greenlift programme check"), "{said}");
    assert!(!said.contains("no open ticket waits"), "{said}");
    assert_eq!((text(&done.stdout), world.asked()), (String::new(), 0));
    let listed = world.run(&["frontier", dir.to_str().expect("utf8")]);
    let said = text(&listed.stderr);
    assert!(
        said.contains("t1 waits on github-release:o/r~2.0: not a valid condition"),
        "{said}"
    );
    assert!(
        said.contains(&format!(
            "next: greenlift programme check {}",
            dir.display()
        )),
        "{said}"
    );
    assert!(!said.contains("waits refresh"), "{said}");
}

#[test]
fn a_refresh_answers_in_json() {
    let world = World::new("json", &quoted());
    let dir = world.map_dir();
    let done = world.run(&["waits", "refresh", dir.to_str().expect("utf8"), "--json"]);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done.stderr));
    let rows: serde_json::Value = serde_json::from_slice(&done.stdout).expect("json");
    assert_eq!(rows[0]["condition"], CONDITION);
    assert_eq!(rows[0]["state"], "unmet");
    assert_eq!(rows[0]["latest"], "v1.0");
    assert!(rows[0]["checked_unix"].as_i64().is_some_and(|at| at > 0));
}

#[test]
fn a_drive_over_every_map_refreshes_only_when_it_is_not_a_dry_run() {
    let world = World::new("all", &quoted());
    let dry = world.run(&["drive", "--all", "--dry-run"]);
    assert_eq!(
        (world.asked(), world.cached().len()),
        (0, 0),
        "{}",
        text(&dry.stderr)
    );
    let pass = world.run(&["drive", "--all"]);
    assert_eq!(world.asked(), 1, "{}", text(&pass.stderr));
    assert_eq!(world.cached().len(), 1);
    assert!(
        text(&pass.stdout).contains("t1 waits on"),
        "{}",
        text(&pass.stdout)
    );
}

#[test]
fn a_relaunch_of_a_waiting_ticket_starts_nothing() {
    let world = World::new("relaunch", &quoted());
    world.hand_driven();
    let dir = world.map_dir();
    let dir = dir.to_str().expect("utf8");
    let refreshed = world.run(&["waits", "refresh", dir]);
    assert_eq!(
        refreshed.status.code(),
        Some(0),
        "{}",
        text(&refreshed.stderr)
    );
    let done = world.run(&["relaunch", "p", "t1", "--dir", dir, "--session", "s-hand"]);
    let said = text(&done.stderr);
    assert_eq!(done.status.code(), Some(8), "{said}");
    // The directory as the map was resolved: a symlinked temp dir reads in full.
    let next = "/alpha/docs/programmes/p, then run this command again";
    assert!(
        said.contains("next: greenlift programme waits refresh /"),
        "{said}"
    );
    assert!(said.contains(next), "{said}");
    assert!(
        said.contains(&format!("t1 waits on {CONDITION}: latest v1.0")),
        "{said}"
    );
    assert!(
        said.contains("nothing started; released the claim of s-hand"),
        "{said}"
    );
    assert!(
        !world.root.join("state/launches").exists()
            || std::fs::read_dir(world.root.join("state/launches"))
                .expect("launches")
                .next()
                .is_none(),
        "{said}"
    );

    // Once the release is out, the same command starts it.
    for entry in world.cached() {
        std::fs::remove_file(entry).expect("forget");
    }
    world.releases("v2.0");
    let refreshed = world.run(&["waits", "refresh", dir]);
    assert_eq!(
        refreshed.status.code(),
        Some(0),
        "{}",
        text(&refreshed.stderr)
    );
    let done = world.run(&["relaunch", "p", "t1", "--dir", dir, "--session", "s-hand"]);
    let said = text(&done.stderr);
    assert_eq!(done.status.code(), Some(0), "{said}");
    assert!(!said.contains("waits on"), "{said}");
    let records = std::fs::read_dir(world.root.join("state/launches")).expect("launches");
    assert!(records.count() > 0, "{said}");
}

#[test]
fn a_sigterm_during_a_refresh_ends_it_at_once() {
    use std::os::unix::process::CommandExt;
    use std::time::{Duration, Instant};
    let world = World::new("sigterm", &quoted());
    let asking = world.root.join("asking");
    world.shim(
        "gh",
        &format!("touch '{}'\nexec sleep 30", asking.display()),
    );
    let dir = world.map_dir();
    let mut command = world.command(&["waits", "refresh", dir.to_str().expect("utf8")]);
    command
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // SAFETY: `signal` is async-signal-safe, and nothing else runs between
    // the fork and the exec.
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            Ok(())
        });
    }
    let mut child = command.spawn().expect("greenlift runs");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !asking.exists() {
        assert!(Instant::now() < deadline, "gh was never asked");
        std::thread::sleep(Duration::from_millis(20));
    }
    let pid = libc::pid_t::try_from(child.id()).expect("pid");
    let sent = Instant::now();
    // SAFETY: the pid is our own live child's.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
    let ended = child.wait().expect("wait");
    assert_eq!(ended.code(), Some(143));
    assert!(
        sent.elapsed() < Duration::from_secs(5),
        "{:?}",
        sent.elapsed()
    );
    // A cut read is never cached as an answer.
    assert!(world.cached().is_empty(), "{:?}", world.cached());
}

#[test]
fn a_relaunch_of_a_ticket_with_an_invalid_entry_names_check() {
    let world = World::new("relaunch-bad", "\"github-release:o/r~2.0\"");
    world.hand_driven();
    let dir = world.map_dir();
    let dir = dir.to_str().expect("utf8");
    let done = world.run(&["relaunch", "p", "t1", "--dir", dir, "--session", "s-hand"]);
    let said = text(&done.stderr);
    assert_eq!(done.status.code(), Some(8), "{said}");
    assert!(
        said.contains("t1 waits on github-release:o/r~2.0: not a valid condition"),
        "{said}"
    );
    assert!(said.contains("next: greenlift programme check /"), "{said}");
    assert!(!said.contains("waits refresh"), "{said}");
    assert_eq!(world.asked(), 0, "{said}");
}
