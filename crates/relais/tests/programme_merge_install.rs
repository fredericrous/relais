//! `relais install --git`, the self-healing config write of `programme
//! claim`, the `doctor` driver line and the `programme check` note
//! (docs/plans/2026-12-18-programme-map-merge-driver.md, Install). Every run
//! uses a scratch repository and state directory.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use greenlift_core::git::git_command;
use greenlift_core::test_support::{short_temp_dir, TempDir};

const BIN: &str = env!("CARGO_BIN_EXE_relais");
const LINE: &str = "docs/programmes/*/map.md merge=programme-map";

const MAP: &str = "# Demo\n\n## Destination\n\nShip it.\n\n## Notes\n\nNone.\n\n## Decisions so far\n\nNone.\n\n## Not yet specified\n\nNone.\n\n## Out of scope\n\nNone.\n";

fn ticket(name: &str) -> String {
    format!(
        "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\nblocked_by = []\n+++\n# {name}\n\n## Question\n\nWhich?\n"
    )
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_command(dir)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim_end().to_string()
}

struct Clone {
    _scratch: TempDir,
    repo: PathBuf,
    state: PathBuf,
}

impl Clone {
    fn new(tag: &str, attributes: Option<&str>, tickets: usize) -> Self {
        let scratch = short_temp_dir(&format!("minst-{tag}"));
        let root = scratch.to_path_buf();
        let repo = root.join("repo");
        let state = root.join("state");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
        let programme = repo.join("docs/programmes/demo");
        std::fs::create_dir_all(&programme).unwrap();
        std::fs::write(programme.join("map.md"), MAP).unwrap();
        for n in 1..=tickets {
            std::fs::write(programme.join(format!("t{n}.md")), ticket(&format!("t{n}"))).unwrap();
        }
        if let Some(text) = attributes {
            std::fs::write(repo.join(".gitattributes"), text).unwrap();
        }
        Self {
            _scratch: scratch,
            repo,
            state,
        }
    }

    fn command(&self, binary: &str, args: &[&str]) -> Command {
        let mut command = Command::new(binary);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("RELAIS_") {
                command.env_remove(&key);
            }
        }
        command
            .env("RELAIS_HERDR", "off")
            .env("RELAIS_STATE_DIR", &self.state)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .current_dir(&self.repo)
            .args(args);
        command
    }

    fn relais(&self, args: &[&str]) -> Output {
        self.command(BIN, args).output().expect("relais runs")
    }

    fn driver(&self) -> Option<String> {
        let out = git_command(&self.repo)
            .args([
                "config",
                "--local",
                "--get-all",
                "merge.programme-map.driver",
            ])
            .output()
            .unwrap();
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    }

    fn attributes(&self) -> String {
        std::fs::read_to_string(self.repo.join(".gitattributes")).unwrap_or_default()
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn the_preview_prints_the_commands_and_the_line_and_writes_nothing() {
    let clone = Clone::new("preview", None, 0);
    let out = clone.relais(&["install", "--git"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("git config merge.programme-map.name 'relais programme map'"));
    assert!(
        text.contains("git config merge.programme-map.driver '"),
        "{text}"
    );
    assert!(text.contains(" programme merge-map %O %A %B %P %L %S %X %Y || {"));
    assert!(text.contains("git config merge.programme-map.recursive text"));
    assert!(text.contains(LINE));
    assert!(text.trim_end().ends_with("re-run with --write to apply"));
    assert_eq!(clone.driver(), None);
    assert_eq!(clone.attributes(), "");
}

#[test]
fn write_sets_the_keys_and_the_line_and_a_second_run_changes_nothing() {
    let clone = Clone::new("write", Some("*.rs text\n"), 0);
    let first = clone.relais(&["install", "--git", "--write"]);
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    let driver = clone.driver().expect("driver key");
    assert!(driver.contains(" programme merge-map "));
    assert_eq!(clone.attributes(), format!("*.rs text\n{LINE}\n"));
    let config = std::fs::read_to_string(clone.repo.join(".git/config")).unwrap();
    let second = clone.relais(&["install", "--git", "--write"]);
    assert_eq!(second.status.code(), Some(0));
    assert!(
        stdout(&second).contains("already current"),
        "{}",
        stdout(&second)
    );
    assert_eq!(clone.attributes(), format!("*.rs text\n{LINE}\n"));
    assert_eq!(
        std::fs::read_to_string(clone.repo.join(".git/config")).unwrap(),
        config
    );
}

#[test]
fn write_rewrites_a_stale_driver_and_keeps_a_text_opt_out() {
    let optout = "docs/programmes/*/map.md merge=text\n";
    let clone = Clone::new("stale", Some(optout), 0);
    git(
        &clone.repo,
        &["config", "merge.programme-map.driver", "/old/relais x"],
    );
    let out = clone.relais(&["install", "--git", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let driver = clone.driver().unwrap();
    assert!(!driver.contains("/old/relais"), "{driver}");
    assert_eq!(clone.attributes(), optout);
    let preview = stdout(&clone.relais(&["install", "--git"]));
    assert!(preview.contains("merge=text"), "{preview}");
    assert!(!preview.contains(&format!("add {LINE}")), "{preview}");
}

#[test]
fn an_install_path_with_a_space_is_quoted_and_a_second_run_is_idempotent() {
    let clone = Clone::new("space", None, 0);
    let bin_dir = clone._scratch.to_path_buf().join("with space");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let binary = bin_dir.join("relais");
    std::fs::copy(BIN, &binary).unwrap();
    let binary = binary.to_str().unwrap().to_string();
    for _ in 0..2 {
        let out = clone
            .command(&binary, &["install", "--git", "--write"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    }
    let driver = clone.driver().unwrap();
    assert!(
        driver.starts_with(&format!("'{binary}' programme merge-map")),
        "{driver}"
    );
    assert_eq!(clone.attributes(), format!("{LINE}\n"));
}

#[test]
fn twenty_parallel_claims_exit_zero_and_write_one_value() {
    let clone = Clone::new("race", Some(&format!("{LINE}\n")), 20);
    let children: Vec<_> = (1..=20)
        .map(|n| {
            let ticket = format!("t{n}");
            let session = format!("s{n}");
            clone
                .command(
                    BIN,
                    &[
                        "programme",
                        "claim",
                        "demo",
                        &ticket,
                        "--dir",
                        clone.repo.to_str().unwrap(),
                        "--session",
                        &session,
                    ],
                )
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .expect("spawns")
        })
        .collect();
    let mut wrote = 0;
    for child in children {
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
        wrote += stderr(&out)
            .matches("wrote merge.programme-map.driver")
            .count();
    }
    assert!(wrote >= 1, "no claim healed the config");
    let value = clone.driver().expect("driver key");
    assert_eq!(value.lines().count(), 1, "one value: {value}");
    assert!(value.contains(" programme merge-map "));
    assert_eq!(clone.attributes(), format!("{LINE}\n"));
}

#[test]
fn a_claim_without_the_attributes_line_leaves_the_config_alone() {
    let clone = Clone::new("noline", None, 1);
    let out = clone.relais(&[
        "programme",
        "claim",
        "demo",
        "t1",
        "--dir",
        clone.repo.to_str().unwrap(),
        "--session",
        "s",
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(clone.driver(), None);
}

#[test]
fn a_claim_is_silent_when_the_driver_is_current() {
    let clone = Clone::new("silent", Some(&format!("{LINE}\n")), 2);
    clone.relais(&["install", "--git", "--write"]);
    let out = clone.relais(&[
        "programme",
        "claim",
        "demo",
        "t1",
        "--dir",
        clone.repo.to_str().unwrap(),
        "--session",
        "s",
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        !stderr(&out).contains("merge.programme-map"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn doctor_reports_missing_stale_and_present_with_the_fix() {
    let clone = Clone::new("doctor", Some(&format!("{LINE}\n")), 0);
    let line = |clone: &Clone| {
        let out = clone.relais(&["doctor"]);
        stdout(&out)
            .lines()
            .find(|l| l.contains("merge_driver"))
            .unwrap_or_default()
            .to_string()
    };
    let missing = line(&clone);
    assert!(
        missing.contains("missing") && missing.contains("fix: relais install --git --write"),
        "{missing}"
    );
    git(
        &clone.repo,
        &[
            "config",
            "merge.programme-map.driver",
            "'/old path/relais' programme merge-map %O",
        ],
    );
    let stale = line(&clone);
    assert!(
        stale.contains("stale")
            && stale.contains("/old path/relais")
            && stale.contains("(from the local config)"),
        "{stale}"
    );
    clone.relais(&["install", "--git", "--write"]);
    let present = line(&clone);
    assert!(
        present.contains("present") && present.contains("(from the local config)"),
        "{present}"
    );
    assert!(!present.contains("fix:"), "{present}");
}

#[test]
fn check_notes_a_missing_line_once_on_stderr_and_not_for_an_opt_out() {
    let programme = |clone: &Clone, extra: &[&str]| {
        let mut args = vec![
            "programme",
            "check",
            clone
                .repo
                .join("docs/programmes/demo")
                .to_str()
                .unwrap()
                .to_string()
                .leak() as &str,
            "--no-fetch",
        ];
        args.extend_from_slice(extra);
        clone.relais(&args)
    };
    let bare = Clone::new("note", None, 0);
    let out = programme(&bare, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).matches("relais install --git --write").count(),
        1,
        "{}",
        stderr(&out)
    );
    let json = programme(&bare, &["--json"]);
    assert_eq!(json.status.code(), Some(0));
    assert!(!stdout(&json).contains("install --git"));
    assert!(serde_json::from_str::<serde_json::Value>(&stdout(&json)).is_ok());

    let optout = Clone::new(
        "note-text",
        Some("docs/programmes/*/map.md merge=text\n"),
        0,
    );
    assert!(!stderr(&programme(&optout, &[])).contains("install --git"));
    let adopted = Clone::new("note-on", Some(&format!("{LINE}\n")), 0);
    assert!(!stderr(&programme(&adopted, &[])).contains("install --git"));
}
