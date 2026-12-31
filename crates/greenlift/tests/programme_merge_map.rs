//! `greenlift programme merge-map` through the real binary: the exit contract
//! (0 merged, 1 refused, 70 internal error), the journal, and a real
//! `git rebase` with the configured driver command from the plan's Install
//! section.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{copy_executable, short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");
const MAP_PATH: &str = "docs/programmes/follow-ups/map.md";

fn fixture(case: &str, name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../greenlift-programme/tests/fixtures/map_merge")
        .join(case)
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

struct Driver {
    _scratch: TempDir,
    root: PathBuf,
}

impl Driver {
    fn new(tag: &str) -> Self {
        let scratch = short_temp_dir(&format!("mergemap-{tag}"));
        let root = scratch.to_path_buf();
        Self {
            _scratch: scratch,
            root,
        }
    }

    fn state(&self) -> PathBuf {
        self.root.join("state")
    }

    fn command(&self, base: &Path, ours: &Path, theirs: &Path) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(["programme", "merge-map"])
            .arg(base)
            .arg(ours)
            .arg(theirs)
            .arg(MAP_PATH)
            .args(["7", "base", "HEAD", "branch"])
            .env("GREENLIFT_STATE_DIR", self.state())
            .env("NO_COLOR", "1");
        command
    }

    /// Write the three inputs and run the driver; `%A` is `a.md`.
    fn run(&self, base: &[u8], ours: &[u8], theirs: &[u8]) -> (Output, Vec<u8>) {
        let (o, a, b) = self.write(base, ours, theirs);
        let out = self.command(&o, &a, &b).output().expect("driver runs");
        (out, std::fs::read(&a).expect("A"))
    }

    fn write(&self, base: &[u8], ours: &[u8], theirs: &[u8]) -> (PathBuf, PathBuf, PathBuf) {
        let paths = (
            self.root.join("o.md"),
            self.root.join("a.md"),
            self.root.join("b.md"),
        );
        std::fs::write(&paths.0, base).expect("O");
        std::fs::write(&paths.1, ours).expect("A");
        std::fs::write(&paths.2, theirs).expect("B");
        paths
    }

    fn journal(&self) -> Vec<serde_json::Value> {
        let path = self.state().join("orchestrator/events.jsonl");
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).expect("json line"))
            .filter(|v: &serde_json::Value| v["kind"] == "map_merge")
            .collect()
    }
}

#[test]
fn a_clean_text_merge_is_written_as_git_made_it() {
    for case in ["f133-r2", "f421-r2"] {
        let driver = Driver::new(case);
        let (out, written) = driver.run(
            &fixture(case, "base.md"),
            &fixture(case, "a.md"),
            &fixture(case, "b.md"),
        );
        assert_eq!(out.status.code(), Some(0), "{case}");
        assert_eq!(written, fixture(case, "expected.md"), "{case}");
        let journal = driver.journal();
        assert_eq!(journal.len(), 1, "{case}");
        assert_eq!(journal[0]["result"], "text");
        assert_eq!(journal[0]["path"], MAP_PATH);
    }
}

#[test]
fn the_corpus_conflicts_merge_to_the_persons_resolution() {
    for case in ["f133-r1", "f421-r1"] {
        let driver = Driver::new(case);
        let (out, written) = driver.run(
            &fixture(case, "base.md"),
            &fixture(case, "a.md"),
            &fixture(case, "b.md"),
        );
        assert_eq!(
            out.status.code(),
            Some(0),
            "{case}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(written, fixture(case, "expected.md"), "{case}");
        assert_eq!(driver.journal()[0]["result"], "merged");
    }
}

#[test]
fn a_clean_text_merge_the_map_rules_reject_is_a_whole_file_conflict() {
    let driver = Driver::new("union");
    let base = fixture("f421-r1", "base.md");
    let union = fixture("f421-union", "union.md");
    let (out, written) = driver.run(&base, &union, &base);
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(written).expect("utf8");
    let expected = format!(
        "{} HEAD\n{}{} base\n{}{}\n{}{} branch\n",
        "<".repeat(7),
        String::from_utf8(union).unwrap(),
        "|".repeat(7),
        String::from_utf8(base.clone()).unwrap(),
        "=".repeat(7),
        String::from_utf8(base).unwrap(),
        ">".repeat(7),
    );
    assert_eq!(text, expected);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("refused:"), "{stderr}");
    assert!(
        stderr.trim_end().ends_with(&format!(
            "resolve the markers in {MAP_PATH}, then: git add {MAP_PATH} && git rebase --continue (or git merge --continue, git cherry-pick --continue)"
        )),
        "{stderr}"
    );
    let journal = driver.journal();
    assert_eq!(journal[0]["result"], "refused");
    assert!(!journal[0]["reasons"].as_array().unwrap().is_empty());
}

#[test]
fn a_driver_killed_after_the_journal_write_leaves_a_untouched() {
    let driver = Driver::new("kill");
    let base = fixture("f421-r1", "base.md");
    let (o, a, b) = driver.write(
        &base,
        &fixture("f421-r1", "a.md"),
        &fixture("f421-r1", "b.md"),
    );
    let mut child = driver
        .command(&o, &a, &b)
        .env("GREENLIFT_MERGE_MAP_HOLD_AFTER_JOURNAL_SECS", "60")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn");
    let started = Instant::now();
    while driver.journal().is_empty() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "no journal line"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().expect("kill");
    child.wait().expect("reap");
    assert_eq!(std::fs::read(&a).unwrap(), fixture("f421-r1", "a.md"));
    let litter: Vec<_> = std::fs::read_dir(&driver.root)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains("greenlift-merge"))
        .collect();
    assert!(litter.is_empty(), "{litter:?}");
}

#[test]
fn an_unreadable_input_exits_70_and_leaves_a_untouched() {
    let driver = Driver::new("unreadable");
    let (o, a, b) = driver.write(b"o\n", b"a\n", b"b\n");
    std::fs::remove_file(&b).unwrap();
    let out = driver.command(&o, &a, &b).output().expect("runs");
    assert_eq!(out.status.code(), Some(70));
    assert_eq!(std::fs::read(&a).unwrap(), b"a\n");
    assert!(driver.journal().is_empty());
}

#[test]
fn help_names_the_exit_codes() {
    let out = Command::new(BIN)
        .args(["programme", "merge-map", "--help"])
        .output()
        .expect("runs");
    assert_eq!(out.status.code(), Some(0));
    let help = String::from_utf8_lossy(&out.stdout);
    for needle in ["0 merged", "1 refused", "70 an internal error"] {
        assert!(help.contains(needle), "{needle}: {help}");
    }
}

fn git(dir: &Path, args: &[&str]) -> Output {
    git_command(dir)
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
        .env("GREENLIFT_STATE_DIR", dir.join("../state"))
        .output()
        .expect("git runs")
}

fn git_ok(dir: &Path, args: &[&str]) {
    let out = git(dir, args);
    assert!(
        out.status.success(),
        "git {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The driver command of the plan's Install section.
fn driver_command(greenlift: &str) -> String {
    let quoted = format!("'{}'", greenlift.replace('\'', "'\\''"));
    format!(
        "{quoted} programme merge-map %O %A %B %P %L %S %X %Y || {{ rc=$?; [ $rc -eq 1 ] && exit 1; echo \"greenlift programme merge-map: driver failed (exit $rc), text merge used; fix: greenlift install --git --write\" >&2; git merge-file --marker-size=%L -L %X -L %S -L %Y %A %O %B; exit $?; }}"
    )
}

const SMALL_BASE: &str = "# T\n\n## Destination\n\nd\n\n## Notes\n\nn\n\n## Decisions so far\n\n- [one](f1.md) first\n\n## Not yet specified\n\n## Out of scope\n";

/// A repository with `main` and `branch` forked from one base commit,
/// the merge driver configured to `greenlift`.
struct Rebase {
    _scratch: TempDir,
    repo: PathBuf,
}

impl Rebase {
    fn new(tag: &str, greenlift: &str, base: &[u8], main: &[u8], branch: &[u8]) -> Self {
        let scratch = short_temp_dir(&format!("rebase-{tag}"));
        let root = scratch.to_path_buf();
        let repo = root.join("repo");
        std::fs::create_dir_all(repo.join("docs/programmes/follow-ups")).unwrap();
        git_ok(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(
            repo.join(".gitattributes"),
            format!("{MAP_PATH} merge=programme-map\n"),
        )
        .unwrap();
        git_ok(
            &repo,
            &[
                "config",
                "merge.programme-map.driver",
                &driver_command(greenlift),
            ],
        );
        git_ok(&repo, &["config", "merge.programme-map.recursive", "text"]);
        let commit = |content: &[u8], message: &str| {
            std::fs::write(repo.join(MAP_PATH), content).unwrap();
            git_ok(&repo, &["add", "-A"]);
            git_ok(&repo, &["commit", "-q", "-m", message]);
        };
        commit(base, "base");
        git_ok(&repo, &["checkout", "-q", "-b", "branch"]);
        commit(branch, "branch");
        git_ok(&repo, &["checkout", "-q", "main"]);
        commit(main, "main");
        git_ok(&repo, &["checkout", "-q", "branch"]);
        Self {
            _scratch: scratch,
            repo,
        }
    }

    fn rebase(&self) -> Output {
        git(&self.repo, &["rebase", "main"])
    }

    fn map(&self) -> String {
        std::fs::read_to_string(self.repo.join(MAP_PATH)).unwrap()
    }

    fn stopped(&self) -> bool {
        self.repo.join(".git/rebase-merge").exists()
    }
}

/// The binary installed under a path with a space in it.
fn spaced_binary(tag: &str) -> (TempDir, String) {
    let scratch = short_temp_dir(&format!("bin-{tag}"));
    let dir = scratch.to_path_buf().join("with space");
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("greenlift");
    copy_executable(Path::new(BIN), &target);
    let path = target.to_string_lossy().into_owned();
    (scratch, path)
}

fn with_notes(note: &str) -> Vec<u8> {
    SMALL_BASE
        .replace("\nn\n", &format!("\n{note}\n"))
        .into_bytes()
}

#[test]
fn a_rebase_merges_a_conflict_the_driver_resolves() {
    let (_bin_dir, greenlift) = spaced_binary("merged");
    let base = fixture("f421-r1", "base.md");
    let repo = Rebase::new(
        "merged",
        &greenlift,
        &base,
        &fixture("f421-r1", "a.md"),
        &fixture("f421-r1", "b.md"),
    );
    let out = repo.rebase();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!repo.stopped());
    assert_eq!(repo.map().into_bytes(), fixture("f421-r1", "expected.md"));
}

#[test]
fn a_rebase_stops_on_a_refusal_with_markers_in_the_file() {
    let (_bin_dir, greenlift) = spaced_binary("refused");
    let repo = Rebase::new(
        "refused",
        &greenlift,
        SMALL_BASE.as_bytes(),
        &with_notes("main note"),
        &with_notes("branch note"),
    );
    let out = repo.rebase();
    assert!(!out.status.success());
    assert!(repo.stopped());
    let map = repo.map();
    assert!(
        map.contains(&"<".repeat(7)) && map.contains("main note") && map.contains("branch note")
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("refused:"), "{stderr}");
    assert!(!stderr.contains("driver failed"), "{stderr}");
}

#[test]
fn a_rebase_stops_with_markers_when_the_binary_is_missing() {
    let repo = Rebase::new(
        "missing",
        "/nonexistent dir/greenlift",
        SMALL_BASE.as_bytes(),
        &with_notes("main note"),
        &with_notes("branch note"),
    );
    let out = repo.rebase();
    assert!(!out.status.success());
    assert!(repo.stopped());
    let map = repo.map();
    assert!(
        map.contains(&"<".repeat(7)) && map.contains("main note") && map.contains("branch note")
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("driver failed"));
}
