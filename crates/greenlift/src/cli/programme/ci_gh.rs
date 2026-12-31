//! The `gh`-backed [`CiSource`]: main's completed runs, their jobs and the
//! open pull requests, each read by one `gh` child that is killed when it
//! outlives its timeout.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::{git_answer, ProgrammeError};
use greenlift_programme::programme::main_ci::{
    parse_github_remote, parse_jobs, parse_runs, CiSource, Job, OpenPr, RepoRef, WorkflowRun,
};
use greenlift_programme::programme::par::par_map;
use serde::Deserialize;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);

/// How many `gh` children run at once in a process, over every repository.
const GH_AT_ONCE: usize = 16;

static GH_SLOTS: Slots = Slots::new(GH_AT_ONCE);

/// A counting limit on the `gh` children that run at once.
pub(crate) struct Slots {
    limit: usize,
    held: Mutex<usize>,
    freed: Condvar,
    #[cfg(test)]
    waiting: std::sync::atomic::AtomicUsize,
}

impl Slots {
    const fn new(limit: usize) -> Self {
        Self {
            limit,
            held: Mutex::new(0),
            freed: Condvar::new(),
            #[cfg(test)]
            waiting: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn held(&self) -> MutexGuard<'_, usize> {
        // A count is whole after any panic.
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A slot, held until it drops. Every holder waits for its child and for
    /// the output it uses under one wall, so the slot is given back by then.
    fn take(&self) -> Slot<'_> {
        let mut held = self.held();
        while *held >= self.limit {
            #[cfg(test)]
            self.waiting
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            held = self
                .freed
                .wait(held)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *held += 1;
        Slot(self)
    }
}

/// One held slot, given back on drop.
struct Slot<'a>(&'a Slots);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.held() -= 1;
        self.0.freed.notify_one();
    }
}

/// Reads CI facts by running `gh`.
pub(crate) struct GhCiSource {
    /// The `gh` program; a field so a test can point it at a shim script.
    pub program: PathBuf,
    /// How long one `gh` child may run before it is killed.
    pub timeout: Duration,
    /// Polled while a child runs; true kills the child.
    pub interrupted: fn() -> bool,
    /// Where each child takes its place before it starts.
    pub slots: &'static Slots,
}

impl Default for GhCiSource {
    fn default() -> Self {
        GhCiSource {
            program: PathBuf::from("gh"),
            timeout: DEFAULT_TIMEOUT,
            interrupted: process_interrupted,
            slots: &GH_SLOTS,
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
        let _slot = self.slots.take();
        // Looked at again here: the signal may have come during the wait.
        if (self.interrupted)() {
            return Err(format!("gh {} interrupted", args.join(" ")));
        }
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
/// /dev/null, and wait for its exit and its output under one `timeout`:
/// `Command::output` cannot time out. A success waits for stdout to end, a
/// failed exit for stderr: a descendant of the child may hold either open.
/// `interrupted` is polled during the wait; when it answers true the call fails
/// with `interrupted`. Returns its stdout, or why it failed with its stderr
/// folded in.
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
    let command = args.join(" ");
    let started = Instant::now();
    let mut exit = None;
    let status = loop {
        if exit.is_none() {
            exit = match child.try_wait() {
                Ok(exit) => exit,
                Err(error) => {
                    let _ = child.kill(); // the wait already failed; the call fails with that error
                    let _ = child.wait(); // reaping only; the call fails with the wait error
                    return Err(format!("{label} could not be waited on: {error}"));
                }
            };
        }
        if let Some(status) = exit {
            let used = if status.success() { &stdout } else { &stderr };
            if used.as_ref().is_none_or(thread::JoinHandle::is_finished) {
                break status;
            }
        }
        if interrupted() {
            let _ = child.kill(); // already exited between the poll and the kill is fine
            let _ = child.wait(); // reaping only; the call fails as interrupted either way
            return Err(format!("{label} {command} interrupted"));
        }
        if started.elapsed() >= timeout {
            // The readers are left to end when a grandchild closes the pipes.
            let _ = child.kill(); // already exited between the poll and the kill is fine
            let _ = child.wait(); // reaping only; the call fails at the wall either way
            return Err(match exit {
                Some(status) if !status.success() => {
                    format!("{label} {command} failed: {status}; stderr still open")
                }
                _ => format!(
                    "{label} {command} timed out after {}s",
                    timeout.as_secs_f32()
                ),
            });
        }
        thread::sleep(POLL);
    };
    if status.success() {
        return collect(stdout).map_err(|reason| format!("{label} {command}: {reason}"));
    }
    match collect(stderr) {
        Ok(text) => Err(format!("{label} {command} failed: {}", text.trim())),
        Err(reason) => Err(format!("{label} {command} failed; {reason}")),
    }
}

/// What a finished reader thread got, as text.
fn collect(handle: Option<thread::JoinHandle<std::io::Result<Vec<u8>>>>) -> Result<String, String> {
    let Some(handle) = handle else {
        return Ok(String::new());
    };
    match handle.join() {
        Ok(Ok(bytes)) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Ok(Err(error)) => Err(format!("its output could not be read: {error}")),
        Err(_) => Err("its output reader panicked".to_string()),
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

    fn jobs_of_runs(&self, repo: &RepoRef, run_ids: &[u64]) -> Vec<Result<Vec<Job>, String>> {
        par_map(run_ids, |id| self.jobs(repo, *id))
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
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use greenlift_core::test_support::shell_script;
    use greenlift_programme::programme::main_ci::{CiSource, OpenPr, RepoRef};

    use super::{
        drain, repo_ref_for, run_timed, Gate, GhCiSource, RepoRefError, Slots, DEFAULT_TIMEOUT,
    };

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
        shell_script(&path, script);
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
            slots: &super::GH_SLOTS,
        }
    }

    /// Slots of the test's own, so that no other test holds one.
    fn own_slots(limit: usize) -> &'static Slots {
        Box::leak(Box::new(Slots::new(limit)))
    }

    /// Waits up to 30 s for `done`.
    fn wait_until(done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "never happened");
            std::thread::yield_now();
        }
    }

    #[test]
    fn two_job_reads_of_one_repository_are_in_flight_together() {
        let dir = scratch("together");
        // Each child answers only once it sees the other one started.
        let script = format!(
            "cd '{}'\ntouch started.$$\nn=0\n\
             while [ \"$(ls started.* | wc -l)\" -lt 2 ]; do\n\
             n=$((n+1)); [ $n -gt 500 ] && exit 1; sleep 0.02\ndone\n\
             echo '{{\"jobs\":[]}}'",
            dir.display()
        );
        let gh = source(shim(&dir, &script), Duration::from_secs(30));
        let answers = gh.jobs_of_runs(&repo(), &[1, 2]);
        assert_eq!(answers, vec![Ok(Vec::new()), Ok(Vec::new())]);
    }

    #[test]
    fn at_most_sixteen_children_run_at_once_over_the_repositories() {
        let dir = scratch("sixteen");
        let script = format!(
            "cd '{}'\ntouch running.$$\nls running.* | wc -l >> counts\n\
             sleep 0.3\nrm running.$$\necho '{{\"jobs\":[]}}'",
            dir.display()
        );
        let mut gh = source(shim(&dir, &script), Duration::from_secs(30));
        gh.slots = own_slots(super::GH_AT_ONCE);
        let runs: Vec<u64> = (1..=16).collect();
        // Three batches of 8 threads: more than the limit would let through.
        std::thread::scope(|scope| {
            for name in ["r", "s", "t"] {
                let (gh, runs) = (&gh, &runs);
                scope.spawn(move || {
                    let repo = RepoRef {
                        name: name.into(),
                        ..repo()
                    };
                    let answers = gh.jobs_of_runs(&repo, runs);
                    assert!(answers.iter().all(Result::is_ok), "{answers:?}");
                });
            }
        });
        let counts = std::fs::read_to_string(dir.join("counts")).unwrap();
        let peak = counts
            .lines()
            .map(|line| line.trim().parse::<usize>().unwrap())
            .max();
        assert!(
            peak.is_some_and(|peak| (2..=16).contains(&peak)),
            "{peak:?}"
        );
        assert_eq!(super::GH_AT_ONCE, 16);
    }

    #[test]
    fn no_child_starts_after_a_signal_not_even_one_that_waited_for_a_slot() {
        static SIGNALLED: AtomicBool = AtomicBool::new(false);
        let dir = scratch("signal-slot");
        let log = dir.join("log");
        let script = format!("echo start >> '{}'\nexec sleep 30", log.display());
        let mut gh = source(shim(&dir, &script), Duration::from_secs(60));
        gh.interrupted = || SIGNALLED.load(Ordering::SeqCst);
        gh.slots = own_slots(1);
        std::thread::scope(|scope| {
            let holder = scope.spawn(|| gh.jobs(&repo(), 1));
            // Not `exists`: the shell creates the file before it writes the line.
            wait_until(|| std::fs::read_to_string(&log).is_ok_and(|text| text == "start\n"));
            let waiter = scope.spawn(|| gh.jobs(&repo(), 2));
            wait_until(|| gh.slots.waiting.load(Ordering::SeqCst) > 0);
            SIGNALLED.store(true, Ordering::SeqCst);
            for read in [holder, waiter] {
                let error = read.join().unwrap().unwrap_err();
                assert!(error.contains("interrupted"), "{error}");
            }
        });
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "start\n");
    }

    #[test]
    fn sixteen_failed_reads_give_their_slots_back() {
        let dir = scratch("failed-slots");
        let fail = dir.join("fail");
        std::fs::write(&fail, "").unwrap();
        let script = format!(
            "[ -e '{}' ] && exit 1\necho '{{\"jobs\":[]}}'",
            fail.display()
        );
        let mut gh = source(shim(&dir, &script), DEFAULT_TIMEOUT);
        gh.slots = own_slots(super::GH_AT_ONCE);
        let runs: Vec<u64> = (1..=16).collect();
        let answers = gh.jobs_of_runs(&repo(), &runs);
        assert!(answers.iter().all(Result::is_err), "{answers:?}");
        assert_eq!(*gh.slots.held(), 0);
        std::fs::remove_file(&fail).unwrap();
        assert_eq!(gh.jobs(&repo(), 17), Ok(Vec::new()));
    }

    #[test]
    fn a_panic_gives_the_slot_back() {
        let slots = own_slots(1);
        let panicked = std::thread::spawn(move || {
            let _slot = slots.take();
            panic!("a read broke");
        })
        .join();
        assert!(panicked.is_err());
        assert_eq!(*slots.held(), 0);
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

    /// `run_timed` on a shim of `script` with no signal, and how long it took.
    fn timed(name: &str, script: &str, wall: u64) -> (Result<String, String>, Duration) {
        let program = shim(&scratch(name), script);
        let wall = Duration::from_secs(wall);
        let started = Instant::now();
        let answer = run_timed(&program, "gh", None, &[], wall, &|| false);
        (answer, started.elapsed())
    }

    #[test]
    fn a_child_that_leaves_stdout_held_fails_at_the_wall() {
        let (answer, took) = timed("held-out", "sleep 30 2>/dev/null &\necho '[]'", 2);
        let error = answer.unwrap_err();
        assert!(error.contains("timed out after 2s"), "{error}");
        assert!(took < Duration::from_secs(15), "{took:?}");
    }

    #[test]
    fn a_success_with_only_stderr_held_is_an_answer() {
        let (answer, took) = timed("held-err", "sleep 30 >/dev/null &\necho '[]'", 60);
        assert_eq!(answer.as_deref(), Ok("[]\n"));
        assert!(took < Duration::from_secs(15), "{took:?}");
    }

    #[test]
    fn a_failed_exit_with_stderr_held_says_the_status() {
        let (answer, took) = timed("held-failed", "sleep 120 >/dev/null &\nexit 3", 10);
        let error = answer.unwrap_err();
        assert!(
            error.contains("failed: exit status: 3; stderr still open"),
            "{error}"
        );
        assert!(took < Duration::from_secs(60), "{took:?}");
    }

    #[test]
    fn a_failed_exit_with_only_stdout_held_reports_stderr() {
        let script = "sleep 30 2>/dev/null &\necho boom >&2\nexit 3";
        let (answer, took) = timed("held-failed-out", script, 60);
        let error = answer.unwrap_err();
        assert!(error.ends_with("failed: boom"), "{error}");
        assert!(took < Duration::from_secs(15), "{took:?}");
    }

    #[test]
    fn output_completed_by_a_descendant_before_the_wall_is_returned_whole() {
        let (answer, _) = timed("late-out", "(sleep 1; echo late) &\necho early", 60);
        assert_eq!(answer.as_deref(), Ok("early\nlate\n"));
    }

    #[test]
    fn a_signal_after_the_exit_ends_the_wait_for_held_output() {
        let program = shim(&scratch("held-signal"), "sleep 30 &");
        let started = Instant::now();
        let check = || started.elapsed() > Duration::from_secs(2);
        let error =
            run_timed(&program, "gh", None, &[], Duration::from_secs(60), &check).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(15), "{error}");
        assert!(error.contains("interrupted"), "{error}");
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
