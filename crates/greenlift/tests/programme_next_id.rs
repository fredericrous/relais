//! `greenlift programme next-id` through the real binary, on a scratch git
//! repository with a local origin and a fake `gh` first on PATH.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");
const FOLLOW_UPS: &str = "docs/programmes/follow-ups";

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
    clone: PathBuf,
    bin: PathBuf,
}

impl World {
    /// A clone whose origin holds `f9-a.md` and `f10-b.md` under the
    /// follow-ups directory, and a `gh` shim that prints `gh_json`
    /// (`None`: no `gh` at all on PATH).
    fn new(tag: &str, gh_json: Option<&str>) -> Self {
        let scratch = short_temp_dir(&format!("nextid-{tag}"));
        let root = scratch.to_path_buf();
        let origin = root.join("origin.git");
        let seed = root.join("seed");
        std::fs::create_dir_all(&seed).expect("seed");
        git(&seed, &["init", "-q", "-b", "main"]);
        let dir = seed.join(FOLLOW_UPS);
        std::fs::create_dir_all(&dir).expect("dir");
        for name in ["map.md", "f9-a.md", "f10-b.md"] {
            std::fs::write(dir.join(name), "x\n").expect("file");
        }
        git(&seed, &["add", "-A"]);
        git(&seed, &["commit", "-q", "-m", "init"]);
        git(
            &root,
            &[
                "clone",
                "-q",
                "--bare",
                "seed",
                origin.to_str().expect("utf8"),
            ],
        );
        git(&root, &["clone", "-q", "origin.git", "clone"]);
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        // Only the tools next-id and the shim run, never the host's
        // directories: a CI runner keeps a real `gh` in /usr/bin.
        let tools = root.join("tools");
        std::fs::create_dir_all(&tools).expect("tools");
        for tool in ["git", "sh", "cat"] {
            std::os::unix::fs::symlink(on_path(tool), tools.join(tool)).expect("tool link");
        }
        if let Some(json) = gh_json {
            let shim = bin.join("gh");
            std::fs::write(&shim, format!("#!/bin/sh\ncat <<'EOF'\n{json}\nEOF\n")).expect("shim");
            std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        Self {
            _scratch: scratch,
            clone: root.join("clone"),
            bin,
        }
    }

    fn next_id(&self, dir: &Path) -> Output {
        let tools = self.bin.with_file_name("tools");
        let path = format!("{}:{}", self.bin.display(), tools.display());
        Command::new(BIN)
            .env("PATH", path)
            .args(["programme", "next-id", "--dir"])
            .arg(dir)
            .output()
            .expect("greenlift runs")
    }

    fn follow_ups(&self) -> PathBuf {
        self.clone.join(FOLLOW_UPS)
    }
}

/// `tool`'s full path on this process's PATH.
fn on_path(tool: &str) -> PathBuf {
    let search = std::env::var_os("PATH").expect("PATH is set");
    std::env::split_paths(&search)
        .map(|dir| dir.join(tool))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| panic!("{tool} is not on PATH"))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn the_highest_id_across_main_and_pr_files_plus_one() {
    let world = World::new(
        "high",
        Some(
            r#"[{"files":[{"path":"docs/programmes/follow-ups/f12-c.md"},{"path":"src/f99.md"}]}]"#,
        ),
    );
    let out = world.next_id(&world.follow_ups());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "f13\n");
}

#[test]
fn an_id_only_on_an_open_pr_is_skipped_past() {
    let world = World::new(
        "pr",
        Some(r#"[{"files":[{"path":"docs/programmes/follow-ups/f11-x.md"}]},{"files":[]}]"#),
    );
    let out = world.next_id(&world.follow_ups());
    assert_eq!(text(&out.stdout), "f12\n");
}

#[test]
fn main_alone_counts_when_no_pr_adds_a_ticket() {
    let world = World::new("main", Some("[]"));
    let out = world.next_id(&world.follow_ups());
    assert_eq!(text(&out.stdout), "f11\n");
}

#[test]
fn gh_absent_exits_3_with_nothing_on_stdout() {
    let world = World::new("nogh", None);
    let out = world.next_id(&world.follow_ups());
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    assert_eq!(
        text(&out.stderr),
        "next-id: cannot answer (gh not installed); run gh auth status, then retry\n"
    );
}

#[test]
fn a_failed_fetch_exits_3_without_the_gh_hint() {
    let world = World::new("nofetch", Some("[]"));
    let origin = world.clone.parent().expect("root").join("origin.git");
    std::fs::rename(&origin, origin.with_extension("moved")).expect("move origin");
    let out = world.next_id(&world.follow_ups());
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    let stderr = text(&out.stderr);
    assert!(
        stderr.starts_with("next-id: cannot answer (git fetch origin failed"),
        "{stderr}"
    );
    assert!(!stderr.contains("gh auth status"), "{stderr}");
}

#[test]
fn a_missing_directory_is_a_usage_error() {
    let world = World::new("usage", Some("[]"));
    let out = world.next_id(&world.clone.join("nope"));
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(text(&out.stdout), "");
}

#[test]
fn a_directory_without_ticket_ids_is_a_usage_error() {
    let world = World::new("empty", Some("[]"));
    let empty = world.clone.join("docs/programmes/none");
    std::fs::create_dir_all(&empty).expect("dir");
    let out = world.next_id(&empty);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
}

#[test]
fn help_lists_the_exit_codes() {
    let out = Command::new(BIN)
        .args(["programme", "next-id", "--help"])
        .output()
        .expect("greenlift runs");
    let help = text(&out.stdout);
    assert!(
        help.contains("Exit codes") && help.contains("3 `gh`"),
        "{help}"
    );
}
