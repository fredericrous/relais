//! The `gh`-backed [`CiSource`]: main's completed runs, their jobs and the
//! open pull requests, each read by one `gh` child that is killed when it
//! outlives its timeout.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::{git_answer, ProgrammeError};
use greenlift_programme::programme::main_ci::{
    parse_github_remote, parse_jobs, parse_runs, CiSource, Job, OpenPr, RepoRef, WorkflowRun,
};
use serde::Deserialize;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);

/// Reads CI facts by running `gh`.
pub(crate) struct GhCiSource {
    /// The `gh` program; a field so a test can point it at a shim script.
    pub program: PathBuf,
    /// How long one `gh` child may run before it is killed.
    pub timeout: Duration,
    /// Polled while a child runs; true kills the child.
    pub interrupted: fn() -> bool,
}

impl Default for GhCiSource {
    fn default() -> Self {
        GhCiSource {
            program: PathBuf::from("gh"),
            timeout: DEFAULT_TIMEOUT,
            interrupted: process_interrupted,
        }
    }
}

/// Whether the process was asked to stop (SIGINT or SIGTERM).
pub(crate) fn process_interrupted() -> bool {
    greenlift_core::procs::interrupt::pending().is_some()
}

#[derive(Deserialize)]
struct PrFile {
    path: String,
}

#[derive(Deserialize)]
struct PrDocument {
    number: u64,
    title: String,
    body: Option<String>,
    #[serde(default)]
    files: Vec<PrFile>,
}

fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<std::io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes)?;
        Ok(bytes)
    })
}

impl GhCiSource {
    /// Run `gh <args>` and return its stdout, or why it failed.
    fn run(&self, args: &[&str]) -> Result<String, String> {
        self.run_in(None, args)
    }

    /// [`Self::run`] with `cwd` as the child's working directory, which `gh`
    /// reads the repository from when it is not told one.
    fn run_in(&self, cwd: Option<&Path>, args: &[&str]) -> Result<String, String> {
        run_timed(
            &self.program,
            "gh",
            cwd,
            args,
            self.timeout,
            &self.interrupted,
        )
        .map_err(add_auth_hint)
    }
}

/// What a `gh` failure that means a login is missing ends with.
pub(super) const AUTH_HINT: &str = " (run gh auth login)";

/// `gh` failures that mean a login is missing get the command that fixes it.
pub(super) fn add_auth_hint(mut message: String) -> String {
    let lower = message.to_ascii_lowercase();
    if ["auth login", "authentication", "not logged", "401"]
        .iter()
        .any(|needle| lower.contains(needle))
    {
        message.push_str(AUTH_HINT);
    }
    message
}

/// Run `program <args>` (named `label` in messages) with stdin from
/// /dev/null, and kill it once `timeout` passes: `Command::output` cannot
/// time out. `interrupted` is polled with the child's exit; when it answers
/// true the child is killed and the call fails with `interrupted`. Returns
/// its stdout, or why it failed with its stderr folded in.
pub(crate) fn run_timed(
    program: &Path,
    label: &str,
    cwd: Option<&Path>,
    args: &[&str],
    timeout: Duration,
    interrupted: &dyn Fn() -> bool,
) -> Result<String, String> {
    let mut command = Command::new(program);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let mut child = command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("NO_COLOR", "1")
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                format!("{label} not installed")
            } else {
                format!("{label} could not start: {error}")
            }
        })?;
    let stdout = child.stdout.take().map(drain);
    let stderr = child.stderr.take().map(drain);
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if interrupted() => {
                let _ = child.kill(); // already exited between the poll and the kill is fine
                let _ = child.wait(); // reaping only; the call fails as interrupted either way
                return Err(format!("{label} {} interrupted", args.join(" ")));
            }
            Ok(None) if started.elapsed() >= timeout => {
                // The readers are left to end when a grandchild closes the pipes.
                let _ = child.kill(); // already exited between the poll and the kill is fine
                let _ = child.wait(); // reaping only; the call fails as timed out either way
                return Err(format!(
                    "{label} {} timed out after {}s",
                    args.join(" "),
                    timeout.as_secs_f32()
                ));
            }
            Ok(None) => thread::sleep(POLL),
            Err(error) => {
                let _ = child.kill(); // the wait already failed; the call fails with that error
                let _ = child.wait(); // reaping only; the call fails with the wait error
                return Err(format!("{label} could not be waited on: {error}"));
            }
        }
    };
    let collect = |handle: Option<thread::JoinHandle<std::io::Result<Vec<u8>>>>| {
        let Some(handle) = handle else {
            return Ok(String::new());
        };
        match handle.join() {
            Ok(Ok(bytes)) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
            Ok(Err(error)) => Err(format!("its output could not be read: {error}")),
            Err(_) => Err("its output reader panicked".to_string()),
        }
    };
    let out = collect(stdout);
    let err = collect(stderr);
    let command = args.join(" ");
    if status.success() {
        return out.map_err(|reason| format!("{label} {command}: {reason}"));
    }
    match err {
        Ok(text) => Err(format!("{label} {command} failed: {}", text.trim())),
        Err(reason) => Err(format!("{label} {command} failed; {reason}")),
    }
}

impl CiSource for GhCiSource {
    fn interrupted(&self) -> bool {
        (self.interrupted)()
    }

    fn completed_runs(&self, repo: &RepoRef) -> Result<Vec<WorkflowRun>, String> {
        let path = format!(
            "repos/{}/{}/actions/runs?branch={}&event=push&status=completed&per_page=20",
            repo.owner, repo.name, repo.default_branch
        );
        parse_runs(&self.run(&["api", &path])?)
    }

    fn jobs(&self, repo: &RepoRef, run_id: u64) -> Result<Vec<Job>, String> {
        let path = format!(
            "repos/{}/{}/actions/runs/{run_id}/jobs?filter=latest&per_page=100",
            repo.owner, repo.name
        );
        parse_jobs(&self.run(&["api", &path])?)
    }

    fn open_prs(&self, repo: &RepoRef) -> Result<Vec<OpenPr>, String> {
        let slug = format!("{}/{}", repo.owner, repo.name);
        let printed = self.run(&[
            "pr",
            "list",
            "--repo",
            &slug,
            "--state",
            "open",
            "--limit",
            "1000",
            "--json",
            "number,title,body,files",
        ])?;
        let documents: Vec<PrDocument> = serde_json::from_str(&printed)
            .map_err(|error| format!("unparsable pull request JSON: {error}"))?;
        Ok(documents
            .into_iter()
            .map(|document| OpenPr {
                number: document.number,
                title: document.title,
                body: document.body.unwrap_or_default(),
                files: document.files.into_iter().map(|file| file.path).collect(),
            })
            .collect())
    }
}

impl GhCiSource {
    /// The paths every open pull request of the repository at `repo_dir`
    /// adds or changes.
    pub(crate) fn open_pr_files(&self, repo_dir: &Path) -> Result<Vec<String>, String> {
        let printed = self.run_in(
            Some(repo_dir),
            &[
                "pr", "list", "--state", "open", "--limit", "1000", "--json", "files",
            ],
        )?;
        #[derive(Deserialize)]
        struct Document {
            #[serde(default)]
            files: Vec<PrFile>,
        }
        let documents: Vec<Document> = serde_json::from_str(&printed)
            .map_err(|error| format!("unparsable pull request JSON: {error}"))?;
        Ok(documents
            .into_iter()
            .flat_map(|document| document.files.into_iter().map(|file| file.path))
            .collect())
    }
}

/// Why [`repo_ref_for`] names no repository.
#[derive(Debug)]
pub(crate) enum RepoRefError {
    /// `origin` is absent or is not on GitHub.
    NotGitHub(String),
    /// git did not answer, so what `origin` is stays unknown.
    Git(ProgrammeError),
}

impl std::fmt::Display for RepoRefError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotGitHub(what) => write!(f, "not a GitHub remote: {what}"),
            Self::Git(error) => write!(f, "{error}"),
        }
    }
}

/// The GitHub repository `repo_dir`'s `origin` points at, with its default
/// branch from `refs/remotes/origin/HEAD`, else `main`.
pub(crate) fn repo_ref_for(gate: &Gate, repo_dir: &Path) -> Result<RepoRef, RepoRefError> {
    // `get-url` exits 2 when there is no such remote.
    let url = git_answer(gate, repo_dir, &["remote", "get-url", "origin"], 2)
        .map_err(RepoRefError::Git)?
        .ok_or_else(|| RepoRefError::NotGitHub(format!("{} has no origin", repo_dir.display())))?;
    let url = url.trim();
    let (owner, name) =
        parse_github_remote(url).ok_or_else(|| RepoRefError::NotGitHub(url.to_string()))?;
    // `symbolic-ref -q` exits 1 when `origin/HEAD` is not set.
    let head = ["symbolic-ref", "-q", "--short", "refs/remotes/origin/HEAD"];
    let default_branch = git_answer(gate, repo_dir, &head, 1)
        .map_err(RepoRefError::Git)?
        .and_then(|head| head.trim().strip_prefix("origin/").map(str::to_string))
        .filter(|branch| !branch.is_empty())
        .unwrap_or_else(|| "main".to_string());
    Ok(RepoRef {
        owner,
        name,
        default_branch,
    })
}

// The tests run `/bin/sh` shims in place of `gh`, so they are unix-only.
#[cfg(all(test, unix))]
mod tests {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{Duration, Instant};

    use greenlift_programme::programme::main_ci::{CiSource, OpenPr, RepoRef};

    use super::{drain, repo_ref_for, run_timed, Gate, GhCiSource, RepoRefError, DEFAULT_TIMEOUT};

    const RUNS: &str =
        include_str!("../../../../greenlift-programme/tests/fixtures/main_ci/runs.json");

    fn scratch(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("greenlift-ci-gh-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path); // a fresh scratch: absence is fine
        std::fs::create_dir_all(&path).expect("scratch");
        path
    }

    fn shim(dir: &Path, script: &str) -> PathBuf {
        let path = dir.join("gh");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn repo() -> RepoRef {
        RepoRef {
            owner: "o".into(),
            name: "r".into(),
            default_branch: "main".into(),
        }
    }

    fn source(program: PathBuf, timeout: Duration) -> GhCiSource {
        GhCiSource {
            program,
            timeout,
            interrupted: || false,
        }
    }

    #[test]
    fn a_hung_child_is_killed_at_the_timeout() {
        let dir = scratch("hang");
        let gh = source(shim(&dir, "exec sleep 5"), Duration::from_secs(1));
        let started = Instant::now();
        let error = gh.completed_runs(&repo()).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(3), "{error}");
        assert!(error.contains("timed out"), "{error}");
    }

    #[test]
    fn an_interrupt_kills_the_child_at_the_next_poll() {
        let dir = scratch("interrupt");
        let program = shim(&dir, "exec sleep 5");
        let polls = std::cell::Cell::new(0);
        let check = || {
            polls.set(polls.get() + 1);
            polls.get() > 1
        };
        let started = Instant::now();
        let error =
            run_timed(&program, "gh", None, &[], Duration::from_secs(30), &check).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(2), "{error}");
        assert!(error.contains("interrupted"), "{error}");
    }

    #[test]
    fn a_reader_error_is_returned_not_turned_into_empty_output() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("pipe broke"))
            }
        }
        let error = drain(Broken).join().unwrap().unwrap_err();
        assert!(error.to_string().contains("pipe broke"), "{error}");
    }

    #[test]
    fn recorded_runs_are_parsed() {
        let dir = scratch("runs");
        std::fs::write(dir.join("runs.json"), RUNS).unwrap();
        let script = format!("cat '{}'", dir.join("runs.json").display());
        let gh = source(shim(&dir, &script), DEFAULT_TIMEOUT);
        assert!(!gh.completed_runs(&repo()).unwrap().is_empty());
    }

    #[test]
    fn the_child_gets_the_documented_arguments_and_environment() {
        let dir = scratch("args");
        let log = dir.join("log");
        let script = format!(
            "echo \"$@ $GH_PROMPT_DISABLED $NO_COLOR\" >> '{}'\necho '{{\"jobs\":[]}}'",
            log.display()
        );
        let gh = source(shim(&dir, &script), DEFAULT_TIMEOUT);
        gh.jobs(&repo(), 7).unwrap();
        let logged = std::fs::read_to_string(&log).unwrap();
        assert_eq!(
            logged.trim(),
            "api repos/o/r/actions/runs/7/jobs?filter=latest&per_page=100 1 1"
        );
    }

    #[test]
    fn open_prs_are_mapped() {
        let dir = scratch("prs");
        let json = r#"[{"number":4,"title":"t","body":null,"files":[{"path":"a/b.rs"}]}]"#;
        let gh = source(shim(&dir, &format!("echo '{json}'")), DEFAULT_TIMEOUT);
        let prs = gh.open_prs(&repo()).unwrap();
        assert_eq!(
            prs,
            vec![OpenPr {
                number: 4,
                title: "t".into(),
                body: String::new(),
                files: vec!["a/b.rs".into()],
            }]
        );
    }

    #[test]
    fn a_missing_program_is_not_installed() {
        let gh = source(PathBuf::from("/nonexistent/gh"), DEFAULT_TIMEOUT);
        let error = gh.completed_runs(&repo()).unwrap_err();
        assert!(error.contains("gh not installed"), "{error}");
    }

    #[test]
    fn stderr_is_folded_in_and_auth_failure_is_hinted() {
        let dir = scratch("auth");
        let gh = source(
            shim(
                &dir,
                "echo 'To get started with GitHub CLI, please run: gh auth login' >&2\nexit 4",
            ),
            DEFAULT_TIMEOUT,
        );
        let error = gh.completed_runs(&repo()).unwrap_err();
        assert!(error.contains("gh auth login"), "{error}");
        assert!(error.contains("get started"), "{error}");
    }

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    }

    #[test]
    fn repo_ref_reads_origin_and_default_branch() {
        let dir = scratch("repo");
        git(&dir, &["init", "-q"]);
        git(&dir, &["remote", "add", "origin", "git@github.com:o/r.git"]);
        let gate = Gate::new(1);
        let found = repo_ref_for(&gate, &dir).unwrap();
        assert_eq!((found.owner.as_str(), found.name.as_str()), ("o", "r"));
        assert_eq!(found.default_branch, "main");
        git(
            &dir,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/trunk",
            ],
        );
        assert_eq!(repo_ref_for(&gate, &dir).unwrap().default_branch, "trunk");
    }

    #[test]
    fn a_non_github_remote_is_refused() {
        let dir = scratch("gitlab");
        git(&dir, &["init", "-q"]);
        git(
            &dir,
            &["remote", "add", "origin", "https://gitlab.com/o/r.git"],
        );
        let error = repo_ref_for(&Gate::new(1), &dir).unwrap_err().to_string();
        assert!(error.starts_with("not a GitHub remote"), "{error}");
    }

    #[test]
    fn an_unreadable_origin_head_is_not_read_as_main() {
        let dir = scratch("bad-head");
        git(&dir, &["init", "-q"]);
        git(&dir, &["remote", "add", "origin", "git@github.com:o/r.git"]);
        let refs = dir.join(".git/refs/remotes/origin");
        std::fs::create_dir_all(&refs).unwrap();
        std::fs::write(refs.join("HEAD"), "not a ref\n").unwrap();
        let error = repo_ref_for(&Gate::new(1), &dir).unwrap_err();
        assert!(matches!(error, RepoRefError::Git(_)), "{error}");
        assert!(error.to_string().contains("git symbolic-ref"), "{error}");
    }

    #[test]
    fn no_origin_is_not_a_github_remote() {
        let dir = scratch("no-origin");
        git(&dir, &["init", "-q"]);
        let error = repo_ref_for(&Gate::new(1), &dir).unwrap_err();
        assert!(matches!(error, RepoRefError::NotGitHub(_)), "{error}");
        assert!(error.to_string().contains("has no origin"), "{error}");
    }
}
