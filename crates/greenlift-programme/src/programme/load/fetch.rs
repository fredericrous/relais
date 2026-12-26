use super::super::gitgate::Gate;
use super::super::sections::prose_lines;
use super::git_stdout;
use greenlift_core::procs::interrupt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a fetch runs before greenlift asks it to stop; git's own ssh and
/// HTTP limits (5 s) normally end it first.
pub const FETCH_BACKSTOP: Duration = Duration::from_secs(10);
/// How long a fetch asked to stop has before it is killed.
pub(super) const FETCH_GRACE: Duration = Duration::from_secs(2);

/// Why a fetch did not refresh origin's refs.
#[derive(Debug)]
pub enum FetchFailureKind {
    /// It was still running at the backstop.
    TimedOut(Duration),
    /// A deferred signal ended it.
    Interrupted,
    /// git ended with a failure; its most telling stderr line.
    Git(String),
    /// git could not be started or waited for.
    Process(std::io::Error),
    /// The gate's budget was spent, so no fetch started.
    OutOfTime,
    /// It was still running at a backstop the gate's budget had shortened
    /// to this.
    CutShort(Duration),
}

impl std::fmt::Display for FetchFailureKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TimedOut(after) => write!(f, "timed out after {} s", after.as_secs()),
            Self::Interrupted => f.write_str("interrupted"),
            Self::Git(line) => f.write_str(line),
            Self::Process(error) => write!(f, "git: {error}"),
            Self::OutOfTime => f.write_str("not started: out of time"),
            Self::CutShort(after) => write!(f, "cut after {} s: out of time", after.as_secs()),
        }
    }
}

/// A fetch that failed, and the lock files it left that were not there
/// before it ran.
#[derive(Debug)]
pub struct FetchFailure {
    pub kind: FetchFailureKind,
    pub locks: Vec<PathBuf>,
}

impl std::fmt::Display for FetchFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.kind)?;
        if !self.locks.is_empty() {
            let named: Vec<String> = self.locks.iter().map(|l| l.display().to_string()).collect();
            write!(
                f,
                "; lock left: {} (remove it if no git is running)",
                named.join(", ")
            )?;
        }
        Ok(())
    }
}

impl FetchFailure {
    /// Whether its gate's budget cut this fetch: it started none, or the
    /// fetch ran into a backstop the budget had shortened.
    pub fn is_cut(&self) -> bool {
        match self.kind {
            FetchFailureKind::OutOfTime | FetchFailureKind::CutShort(_) => true,
            FetchFailureKind::TimedOut(_)
            | FetchFailureKind::Interrupted
            | FetchFailureKind::Git(_)
            | FetchFailureKind::Process(_) => false,
        }
    }

    /// Whether git could not start for lack of file descriptors, even on
    /// its retry alone.
    pub fn is_out_of_files(&self) -> bool {
        matches!(&self.kind, FetchFailureKind::Process(error) if super::super::gitgate::is_out_of_files(error))
    }
}

impl std::error::Error for FetchFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.kind {
            FetchFailureKind::Process(error) => Some(error),
            FetchFailureKind::TimedOut(_)
            | FetchFailureKind::Interrupted
            | FetchFailureKind::Git(_)
            | FetchFailureKind::OutOfTime
            | FetchFailureKind::CutShort(_) => None,
        }
    }
}

/// Whether the repository names an `origin` remote.
pub fn has_origin(gate: &Gate, repo: &Path) -> bool {
    git_stdout(gate, repo, &["remote", "get-url", "origin"]).is_ok() // exit 2: no such remote
}

/// The line of git's stderr that says why: the first `fatal:` or `error:`
/// line, else the first non-empty one (a `warning:` often comes first).
pub(in crate::programme) fn telling_line(stderr: &str) -> Option<String> {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines
        .iter()
        .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
        .or_else(|| lines.first())
        .map(ToString::to_string)
}

/// `git fetch --prune -q origin` in `repo`, bounded by `backstop`
/// (SPEC §31; callers pass [`FETCH_BACKSTOP`]).
///
/// The child stays in greenlift's own process group, so a terminal Ctrl-C
/// reaches git and its ssh, and git removes its own lock files; the
/// backstop asks it to stop with SIGTERM, which git also cleans up after,
/// and kills it when it did not stop within the grace period. A parent
/// that signals greenlift's pid alone (a `timeout(1)`, a hook's limit) ends
/// greenlift and its backstop: git then runs on, bounded only by the ssh and
/// HTTP limits set here (about 5 s), and not at all over a local or `ext::`
/// transport.
///
/// The fetch runs under a permit of the git gate (`super::super::gitgate`), held
/// for the fetch process alone: [`common_dir`] runs git under its own
/// permit, so it is never called while the fetch holds one.
///
/// On a gate with a budget the backstop is at most what is left of it.
/// The git common directory is resolved before the fetch, so a fetch that
/// spends the budget still names the locks it left.
pub fn fetch_origin(gate: &Gate, repo: &Path, backstop: Duration) -> Result<(), FetchFailure> {
    let common = common_dir(gate, repo);
    let locks_of = || common.as_deref().map(locks_under).unwrap_or_default();
    let locks_before = locks_of();
    let walled = || {
        let allowed = gate.wall(backstop).ok_or(FetchFailureKind::OutOfTime)?;
        match fetch_process(repo, allowed.limit) {
            Err(FetchFailureKind::TimedOut(after)) if allowed.shortened => {
                gate.cut();
                Err(FetchFailureKind::CutShort(after))
            }
            fetched => fetched,
        }
    };
    gate.run(
        walled,
        |kind| matches!(kind, FetchFailureKind::Process(e) if super::super::gitgate::is_out_of_files(e)),
    )
    .map_err(|kind| {
        let mut locks = locks_of();
        locks.retain(|lock| !locks_before.contains(lock));
        FetchFailure { kind, locks }
    })
}

/// A git in `repo` that talks to a remote, and fails rather than ask for a
/// password or wait on a dead line.
pub(in crate::programme) fn remote_git(repo: &Path) -> std::process::Command {
    let mut command = greenlift_core::git::git_command(repo);
    command
        .args(["-c", "credential.interactive=never"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=5 -o ServerAliveCountMax=1",
        )
        .env("GIT_HTTP_LOW_SPEED_LIMIT", "1000")
        .env("GIT_HTTP_LOW_SPEED_TIME", "5");
    command
}

/// One `git fetch` process of [`fetch_origin`], spawned, watched and reaped.
pub(super) fn fetch_process(repo: &Path, backstop: Duration) -> Result<(), FetchFailureKind> {
    use std::io::Read;
    let mut command = remote_git(repo);
    command
        .args(["fetch", "--prune", "-q", "origin"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let mut child = command.spawn().map_err(FetchFailureKind::Process)?;
    let stderr = child.stderr.take();
    // Drained on its own thread so a chatty git never blocks on the pipe;
    // an ssh orphaned by the kill may hold it open, so it is joined only
    // when git ended on its own, and otherwise ends with that ssh.
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = stderr {
            drop(pipe.read_to_string(&mut text)); // a partial read still names the failure
        }
        text
    });
    let started = std::time::Instant::now();
    let mut asked: Option<std::time::Instant> = None;
    let mut killed = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => {
                drop(child.kill()); // already gone: the wait below returns at once
                drop(child.wait()); // reaped so no zombie outlives the error
                return Err(FetchFailureKind::Process(e));
            }
        }
        match asked {
            None if started.elapsed() >= backstop || interrupt::pending().is_some() => {
                drop(greenlift_core::procs::terminate(child.id())); // already gone: the next try_wait says so
                asked = Some(std::time::Instant::now());
            }
            Some(at) if !killed && at.elapsed() >= FETCH_GRACE => {
                drop(child.kill()); // already reaped: the next try_wait says so
                killed = true;
            }
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if asked.is_some() && interrupt::pending().is_some() {
        return Err(FetchFailureKind::Interrupted);
    }
    if asked.is_some() {
        return Err(FetchFailureKind::TimedOut(backstop));
    }
    if status.success() {
        return Ok(());
    }
    let text = reader.join().unwrap_or_default();
    Err(FetchFailureKind::Git(
        telling_line(&text).unwrap_or_else(|| "git fetch failed".to_string()),
    ))
}

/// The repository's common git directory, when git can name it.
fn common_dir(gate: &Gate, repo: &Path) -> Option<PathBuf> {
    git_stdout(
        gate,
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .ok()
    .map(|printed| PathBuf::from(printed.trim()))
}

/// The `*.lock` files at the top of `common`, the repository's common git
/// directory, and under its `refs/`, where a fetch takes its locks.
pub(super) fn locks_under(common: &Path) -> Vec<PathBuf> {
    let mut locks = Vec::new();
    let mut pending = vec![(common.to_path_buf(), false), (common.join("refs"), true)];
    while let Some((dir, recurse)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for path in entries.filter_map(Result::ok).map(|e| e.path()) {
            if path.is_dir() {
                if recurse {
                    pending.push((path, true));
                }
            } else if path.extension().is_some_and(|ext| ext == "lock") {
                locks.push(path);
            }
        }
    }
    locks.sort();
    locks
}

/// Whether a map has a `## Handoff` heading outside a fenced code block.
pub fn has_handoff(map_text: &str) -> bool {
    let lines: Vec<&str> = map_text.lines().collect();
    prose_lines(&lines, 0)
        .into_iter()
        .any(|(_, line)| line.trim_end() == "## Handoff")
}
