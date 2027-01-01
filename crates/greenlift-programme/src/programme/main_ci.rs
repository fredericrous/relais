//! Pure judgement of main's CI health, per job and never from a run's
//! conclusion. Reading `gh` output is the caller's job through [`CiSource`];
//! nothing here performs I/O.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::say::say;

/// The environment variable that overrides the main-red guard.
pub const GUARD_ENV: &str = "GREENLIFT_MAIN_RED_GUARD";

/// Where the guard's setting came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardSource {
    Env,
    MachineToml,
    Default,
}

/// Whether the main-red guard is on, where that came from, and a warning
/// when the environment value was not understood.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardSetting {
    pub on: bool,
    pub source: GuardSource,
    pub warning: Option<String>,
}

/// Resolve the guard: `GREENLIFT_MAIN_RED_GUARD`, then machine.toml
/// `[drive] main_red_guard`, then on. An empty value is unset; an
/// unrecognised one leaves the lower sources in charge and warns.
pub fn guard_setting(env: &dyn Fn(&str) -> Option<String>, machine: Option<bool>) -> GuardSetting {
    let lower = |warning: Option<String>| match machine {
        Some(on) => GuardSetting {
            on,
            source: GuardSource::MachineToml,
            warning,
        },
        None => GuardSetting {
            on: true,
            source: GuardSource::Default,
            warning,
        },
    };
    let raw = env(GUARD_ENV).unwrap_or_default();
    let word = raw.trim().to_ascii_lowercase();
    match word.as_str() {
        "" => lower(None),
        "off" | "0" | "false" => GuardSetting {
            on: false,
            source: GuardSource::Env,
            warning: None,
        },
        "on" | "1" | "true" => GuardSetting {
            on: true,
            source: GuardSource::Env,
            warning: None,
        },
        _ => lower(Some(format!(
            "{GUARD_ENV}={raw:?} is not recognised; use off, 0, false, on, 1 or true"
        ))),
    }
}

/// How many earlier runs a failure streak is walked back through.
const STREAK_WALK_BACK: usize = 10;

/// How far a run, job or step has got; every state the guard does not tell
/// apart is `Other`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Completed,
    InProgress,
    Queued,
    #[serde(other)]
    Other,
}

/// How a completed run, job or step ended; every ending the guard does not
/// tell apart is `Other`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Conclusion {
    Success,
    Failure,
    Cancelled,
    Skipped,
    Neutral,
    TimedOut,
    #[serde(other)]
    Other,
}

/// One workflow run from `actions/runs` (`workflow_runs` array).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WorkflowRun {
    pub id: u64,
    /// The workflow's name.
    pub name: String,
    pub head_sha: String,
    pub run_attempt: u32,
    pub status: RunStatus,
    pub conclusion: Option<Conclusion>,
    pub created_at: String,
}

/// One step of a job.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Step {
    pub status: RunStatus,
    #[serde(default)]
    pub conclusion: Option<Conclusion>,
}

/// One job from `runs/<id>/jobs` (`jobs` array).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Job {
    pub name: String,
    pub status: RunStatus,
    pub conclusion: Option<Conclusion>,
    pub run_attempt: u32,
    #[serde(default)]
    pub steps: Vec<Step>,
}

impl Job {
    /// Failed means conclusion `failure` with at least one step that ran to
    /// completion; a cancelled, skipped or never-started job is not a failure.
    pub fn failed(&self) -> bool {
        self.conclusion == Some(Conclusion::Failure)
            && self
                .steps
                .iter()
                .any(|step| step.status == RunStatus::Completed)
    }
}

/// A run with its jobs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunJobs {
    pub run: WorkflowRun,
    pub jobs: Vec<Job>,
}

/// A job that failed in the newest run only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuspectJob {
    pub name: String,
    pub sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Green,
    Suspect {
        jobs: Vec<SuspectJob>,
    },
    Red {
        /// Full sha where the oldest red streak began.
        since: String,
        /// Sorted job names.
        jobs: Vec<String>,
    },
    Unknown(String),
}

/// A repository on GitHub and its default branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoRef {
    pub owner: String,
    pub name: String,
    pub default_branch: String,
}

/// An open pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPr {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub files: Vec<String>,
}

/// Where CI facts come from; the real implementation lives outside this crate.
pub trait CiSource {
    fn completed_runs(&self, repo: &RepoRef) -> Result<Vec<WorkflowRun>, String>;
    fn jobs(&self, repo: &RepoRef, run_id: u64) -> Result<Vec<Job>, String>;
    fn open_prs(&self, repo: &RepoRef) -> Result<Vec<OpenPr>, String>;
    /// [`Self::jobs`] for each of `run_ids`, one answer each in the asked
    /// order; a read not started is an error.
    fn jobs_of_runs(&self, repo: &RepoRef, run_ids: &[u64]) -> Vec<Result<Vec<Job>, String>> {
        run_ids.iter().map(|id| self.jobs(repo, *id)).collect()
    }
    /// Whether a signal asks the process to stop, so that a read which failed
    /// was cut and says nothing about the repository.
    fn interrupted(&self) -> bool {
        false
    }
}

#[derive(Deserialize)]
struct RunsDocument {
    workflow_runs: Vec<WorkflowRun>,
}

#[derive(Deserialize)]
struct JobsDocument {
    jobs: Vec<Job>,
}

/// Parse gh's `actions/runs` JSON.
pub fn parse_runs(json: &str) -> Result<Vec<WorkflowRun>, String> {
    serde_json::from_str::<RunsDocument>(json)
        .map(|document| document.workflow_runs)
        .map_err(|error| format!("unparsable runs JSON: {error}"))
}

/// Parse gh's `runs/<id>/jobs` JSON.
pub fn parse_jobs(json: &str) -> Result<Vec<Job>, String> {
    serde_json::from_str::<JobsDocument>(json)
        .map(|document| document.jobs)
        .map_err(|error| format!("unparsable jobs JSON: {error}"))
}

/// `(owner, repo)` of a github.com remote URL, in https or scp form.
pub fn parse_github_remote(url: &str) -> Option<(String, String)> {
    let path = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("git@github.com:"))?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let valid = |part: &str| !part.is_empty() && !part.contains('/');
    (valid(owner) && valid(name)).then(|| (owner.to_string(), name.to_string()))
}

fn failed_in(run: &RunJobs, name: &str) -> bool {
    run.jobs.iter().any(|job| job.name == name && job.failed())
}

/// Judge main from its completed runs with their jobs. Runs are grouped by
/// workflow and ordered newest first; a run that is not completed is ignored.
///
/// A job is red when it failed in the newest run and in the previous run of
/// its workflow, or when it failed in the newest run and that run's
/// `run_attempt` is 2 or more. The second is an inference: `filter=latest`
/// hides attempt 1, so a re-run flake that fails again is red after one run.
/// A job that failed in the newest run only is suspect.
pub fn judge(runs: &[RunJobs]) -> Verdict {
    let mut workflows: BTreeMap<&str, Vec<&RunJobs>> = BTreeMap::new();
    for run in runs
        .iter()
        .filter(|run| run.run.status == RunStatus::Completed)
    {
        workflows.entry(&run.run.name).or_default().push(run);
    }
    if workflows.is_empty() {
        return Verdict::Unknown("no completed run on main".to_string());
    }

    let mut red: Vec<String> = Vec::new();
    let mut oldest_since: Option<(&str, &str)> = None;
    let mut suspects: Vec<SuspectJob> = Vec::new();

    for group in workflows.values_mut() {
        group.sort_by(|a, b| b.run.created_at.cmp(&a.run.created_at));
        let newest = group[0];
        for job in newest.jobs.iter().filter(|job| job.failed()) {
            let name = job.name.as_str();
            let previous_failed = group.get(1).is_some_and(|run| failed_in(run, name));
            // The job's own attempt, not the run's: re-running one job bumps
            // the run's attempt while a job left alone keeps attempt 1.
            if !previous_failed && job.run_attempt < 2 {
                suspects.push(SuspectJob {
                    name: name.to_string(),
                    sha: newest.run.head_sha.clone(),
                });
                continue;
            }
            let streak_start = group
                .iter()
                .skip(1)
                .take(STREAK_WALK_BACK)
                .take_while(|run| failed_in(run, name))
                .last()
                .unwrap_or(&newest);
            let since = (
                streak_start.run.created_at.as_str(),
                streak_start.run.head_sha.as_str(),
            );
            if oldest_since.is_none_or(|current| since.0 < current.0) {
                oldest_since = Some(since);
            }
            red.push(name.to_string());
        }
    }

    if let Some((_, since)) = oldest_since {
        red.sort();
        red.dedup();
        return Verdict::Red {
            since: since.to_string(),
            jobs: red,
        };
    }
    if suspects.is_empty() {
        Verdict::Green
    } else {
        suspects.sort_by(|a, b| (&a.name, &a.sha).cmp(&(&b.name, &b.sha)));
        Verdict::Suspect { jobs: suspects }
    }
}

/// How long a cached verdict answers without a source call.
pub const CACHE_TTL: Duration = Duration::from_secs(5 * 60);

/// A leftover temp file older than this is removed on refresh.
const STALE_TEMP: Duration = Duration::from_secs(60 * 60);

/// Runs of one workflow whose jobs are always read.
const JUDGED_RUNS: usize = 2;

/// A filesystem-safe key for a repository's cache file, e.g. `owner__name`.
pub fn repo_key(repo: &RepoRef) -> String {
    let safe = |part: &str| -> String {
        part.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    format!("{}__{}", safe(&repo.owner), safe(&repo.name))
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum CachedVerdict {
    Green,
    Suspect { jobs: Vec<(String, String)> },
    Red { since: String, jobs: Vec<String> },
    Unknown { reason: String },
}

impl From<&Verdict> for CachedVerdict {
    fn from(verdict: &Verdict) -> Self {
        match verdict {
            Verdict::Green => Self::Green,
            Verdict::Suspect { jobs } => Self::Suspect {
                jobs: jobs
                    .iter()
                    .map(|job| (job.name.clone(), job.sha.clone()))
                    .collect(),
            },
            Verdict::Red { since, jobs } => Self::Red {
                since: since.clone(),
                jobs: jobs.clone(),
            },
            Verdict::Unknown(reason) => Self::Unknown {
                reason: reason.clone(),
            },
        }
    }
}

impl From<CachedVerdict> for Verdict {
    fn from(cached: CachedVerdict) -> Self {
        match cached {
            CachedVerdict::Green => Self::Green,
            CachedVerdict::Suspect { jobs } => Self::Suspect {
                jobs: jobs
                    .into_iter()
                    .map(|(name, sha)| SuspectJob { name, sha })
                    .collect(),
            },
            CachedVerdict::Red { since, jobs } => Self::Red { since, jobs },
            CachedVerdict::Unknown { reason } => Self::Unknown(reason),
        }
    }
}

/// The last red verdict's streak start and jobs, carried through `Unknown`
/// reads so an outage does not forget when the red began.
#[derive(Clone, Serialize, Deserialize)]
struct LastRed {
    since: String,
    jobs: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct CacheFile {
    read_at_secs: u64,
    verdict: CachedVerdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_red: Option<LastRed>,
}

impl CacheFile {
    /// The red this file remembers: its own verdict when red, what it carried
    /// when `Unknown`, nothing after green or suspect.
    fn remembered_red(&self) -> Option<LastRed> {
        match &self.verdict {
            CachedVerdict::Red { since, jobs } => Some(LastRed {
                since: since.clone(),
                jobs: jobs.clone(),
            }),
            CachedVerdict::Unknown { .. } => self.last_red.clone(),
            CachedVerdict::Green | CachedVerdict::Suspect { .. } => None,
        }
    }
}

/// Whether a read may create or change files under the cache directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheWrites {
    ReadOnly,
    Write,
}

/// Says once per process that a cache file could not be written; later
/// failures only cost a re-fetch and stay quiet.
fn warn_cache_unwritable(path: &Path, error: &std::io::Error) {
    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        say(format_args!(
            "greenlift: main CI cache {} is not writable ({error}); reads will not be cached",
            path.display()
        ));
    }
}

fn epoch_secs(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn read_cache(path: &Path) -> Option<CacheFile> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// What `repo`'s cache file under `cache_dir` last recorded, whatever its
/// age; `None` when there is no readable file. Never touches the network or
/// the directory.
pub fn cached_verdict(cache_dir: &Path, repo: &RepoRef) -> Option<Verdict> {
    read_cache(&cache_dir.join(format!("{}.json", repo_key(repo)))).map(|file| file.verdict.into())
}

/// Write `text` to `path` through a temp file in the same directory and a rename.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".{}.tmp", std::process::id()));
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp); // ours; if this fails too, the next refresh sweeps it
    })
}

fn remove_stale_temps(dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "tmp") {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > STALE_TEMP);
        if old {
            let _ = std::fs::remove_file(&path); // another refresh may have just renamed it away
        }
    }
}

/// The file that keeps one completed run's jobs.
fn jobs_path(cache_dir: &Path, run_id: u64) -> PathBuf {
    cache_dir.join("jobs").join(format!("{run_id}.json"))
}

fn store_jobs(cache_dir: &Path, run_id: u64, jobs: &[Job]) {
    let path = jobs_path(cache_dir, run_id);
    let stored = serde_json::to_string(jobs)
        .map_err(std::io::Error::other)
        .and_then(|text| {
            std::fs::create_dir_all(cache_dir.join("jobs"))?;
            write_atomic(&path, &text)
        });
    if let Err(error) = stored {
        warn_cache_unwritable(&path, &error);
    }
}

/// The jobs of each completed run, in the runs' order: from
/// `<cache_dir>/jobs/<id>.json` when there, else from the source, and stored
/// there when `writes` is `Write`.
fn read_jobs(
    source: &dyn CiSource,
    repo: &RepoRef,
    runs: &[&WorkflowRun],
    cache_dir: &Path,
    writes: CacheWrites,
) -> Vec<Result<RunJobs, String>> {
    let cached: Vec<Option<Vec<Job>>> = runs
        .iter()
        .map(|run| {
            std::fs::read_to_string(jobs_path(cache_dir, run.id))
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
        })
        .collect();
    let missing: Vec<u64> = runs
        .iter()
        .zip(&cached)
        .filter(|(_, jobs)| jobs.is_none())
        .map(|(run, _)| run.id)
        .collect();
    let mut answers = if missing.is_empty() {
        Vec::new()
    } else {
        source.jobs_of_runs(repo, &missing)
    }
    .into_iter();
    runs.iter()
        .zip(cached)
        .map(|(run, cached)| {
            let jobs = match cached {
                Some(jobs) => jobs,
                None => {
                    let jobs = answers
                        .next()
                        .unwrap_or_else(|| Err(format!("jobs of run {} not read", run.id)))?;
                    if writes == CacheWrites::Write {
                        store_jobs(cache_dir, run.id, &jobs);
                    }
                    jobs
                }
            };
            Ok(RunJobs {
                run: (*run).clone(),
                jobs,
            })
        })
        .collect()
}

fn newest_red(newest: &RunJobs, previous: Option<&RunJobs>) -> bool {
    newest
        .jobs
        .iter()
        .filter(|job| job.failed())
        .any(|job| job.run_attempt >= 2 || previous.is_some_and(|run| failed_in(run, &job.name)))
}

fn fetch_verdict(
    source: &dyn CiSource,
    repo: &RepoRef,
    cache_dir: &Path,
    writes: CacheWrites,
) -> Result<Verdict, String> {
    let runs = source.completed_runs(repo)?;
    let mut workflows: BTreeMap<String, Vec<WorkflowRun>> = BTreeMap::new();
    for run in runs
        .into_iter()
        .filter(|run| run.status == RunStatus::Completed)
    {
        workflows.entry(run.name.clone()).or_default().push(run);
    }
    for group in workflows.values_mut() {
        group.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    }
    let newest: Vec<&WorkflowRun> = workflows
        .values()
        .flat_map(|group| group.iter().take(JUDGED_RUNS))
        .collect();
    let mut reads = read_jobs(source, repo, &newest, cache_dir, writes).into_iter();
    // The workflows before the first failed read: their walk-back errors
    // come before that one.
    let mut taken: Vec<(&[WorkflowRun], Vec<RunJobs>)> = Vec::new();
    let mut failed = None;
    for group in workflows.values() {
        let of_group = reads.by_ref().take(group.len().min(JUDGED_RUNS));
        match of_group.collect::<Result<Vec<_>, _>>() {
            Ok(runs) => taken.push((group, runs)),
            Err(error) => {
                failed = Some(error);
                break;
            }
        }
    }
    let walked = |runs: &[RunJobs]| newest_red(&runs[0], runs.get(1));
    let older: Vec<&WorkflowRun> = taken
        .iter()
        .filter(|(_, runs)| walked(runs))
        .flat_map(|(group, _)| group.iter().skip(JUDGED_RUNS).take(STREAK_WALK_BACK))
        .collect();
    let mut reads = read_jobs(source, repo, &older, cache_dir, writes).into_iter();
    let mut judged: Vec<RunJobs> = Vec::new();
    for (group, mut runs) in taken {
        if walked(&runs) {
            let count = group
                .len()
                .saturating_sub(JUDGED_RUNS)
                .min(STREAK_WALK_BACK);
            for read in reads.by_ref().take(count) {
                runs.push(read?);
            }
        }
        judged.extend(runs);
    }
    match failed {
        Some(error) => Err(error),
        None => Ok(judge(&judged)),
    }
}

/// A verdict and when it was read from the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerdictRead {
    pub verdict: Verdict,
    /// Seconds since the epoch; a cache hit keeps its file's own time. `None`
    /// when a signal cut the read: it is not to be remembered.
    pub read_at_secs: Option<u64>,
}

/// Main's verdict for `repo`, from `<cache_dir>/<repo_key>.json` while it is
/// younger than [`CACHE_TTL`], else read through `source` and cached. Any
/// source failure is `Unknown`, which is cached for the TTL like any verdict.
/// With [`CacheWrites::ReadOnly`] nothing under `cache_dir` is created or
/// changed. The last red's `since` and jobs survive `Unknown` reads and are
/// forgotten on green or suspect. A read cut by a signal writes no verdict.
pub fn read_verdict(
    source: &dyn CiSource,
    repo: &RepoRef,
    cache_dir: &Path,
    now: SystemTime,
    writes: CacheWrites,
) -> Verdict {
    read_verdict_at(source, repo, cache_dir, now, writes).verdict
}

/// [`read_verdict`], with the time the verdict was read.
pub fn read_verdict_at(
    source: &dyn CiSource,
    repo: &RepoRef,
    cache_dir: &Path,
    now: SystemTime,
    writes: CacheWrites,
) -> VerdictRead {
    let cache_path = cache_dir.join(format!("{}.json", repo_key(repo)));
    let previous = read_cache(&cache_path);
    if let Some(file) = &previous {
        let now_secs = epoch_secs(now);
        if file.read_at_secs <= now_secs && now_secs - file.read_at_secs < CACHE_TTL.as_secs() {
            return VerdictRead {
                verdict: file.verdict.clone().into(),
                read_at_secs: Some(file.read_at_secs),
            };
        }
    }
    if writes == CacheWrites::Write {
        remove_stale_temps(cache_dir, now);
        remove_stale_temps(&cache_dir.join("jobs"), now);
    }
    let fetched = fetch_verdict(source, repo, cache_dir, writes);
    if let Err(reason) = &fetched {
        if source.interrupted() {
            return VerdictRead {
                verdict: Verdict::Unknown(reason.clone()),
                read_at_secs: None,
            };
        }
    }
    let mut verdict = fetched.unwrap_or_else(Verdict::Unknown);
    let remembered = previous.as_ref().and_then(CacheFile::remembered_red);
    if let (Verdict::Red { since, jobs }, Some(last)) = (&mut verdict, &remembered) {
        if jobs.iter().any(|name| last.jobs.contains(name)) {
            since.clone_from(&last.since);
        }
    }
    if writes == CacheWrites::Write {
        let file = CacheFile {
            read_at_secs: epoch_secs(now),
            verdict: CachedVerdict::from(&verdict),
            last_red: remembered.filter(|_| matches!(verdict, Verdict::Unknown(_))),
        };
        let stored = serde_json::to_string(&file)
            .map_err(std::io::Error::other)
            .and_then(|text| {
                std::fs::create_dir_all(cache_dir)?;
                write_atomic(&cache_path, &text)
            });
        if let Err(error) = stored {
            warn_cache_unwritable(&cache_path, &error);
        }
    }
    VerdictRead {
        verdict,
        read_at_secs: Some(epoch_secs(now)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEWEST: &str = include_str!("../../tests/fixtures/main_ci/jobs-50051335996.json");
    const PREVIOUS: &str = include_str!("../../tests/fixtures/main_ci/jobs-50043086753.json");
    const CANCELLED: &str = include_str!("../../tests/fixtures/main_ci/jobs-50294031023.json");

    fn run(id: u64, sha: &str, created: &str, attempt: u32, status: RunStatus) -> WorkflowRun {
        WorkflowRun {
            id,
            name: "CI".into(),
            head_sha: sha.into(),
            run_attempt: attempt,
            status,
            conclusion: None,
            created_at: created.into(),
        }
    }

    fn job(name: &str, conclusion: Option<Conclusion>, steps: usize) -> Job {
        Job {
            name: name.into(),
            status: RunStatus::Completed,
            conclusion,
            run_attempt: 1,
            steps: (0..steps)
                .map(|_| Step {
                    status: RunStatus::Completed,
                    conclusion: None,
                })
                .collect(),
        }
    }

    fn failing(name: &str) -> Vec<Job> {
        vec![job(name, Some(Conclusion::Failure), 3)]
    }

    fn passing(name: &str) -> Vec<Job> {
        vec![job(name, Some(Conclusion::Success), 3)]
    }

    fn entry(run: WorkflowRun, jobs: Vec<Job>) -> RunJobs {
        RunJobs { run, jobs }
    }

    #[test]
    fn recorded_fixtures_make_windows_red_since_streak_start() {
        let newest_jobs = parse_jobs(NEWEST).unwrap();
        let previous_jobs = parse_jobs(PREVIOUS).unwrap();
        let name = "test (windows-latest)";
        assert!(newest_jobs.iter().any(|j| j.name == name && j.failed()));
        assert!(previous_jobs.iter().any(|j| j.name == name && j.failed()));
        let runs = [
            entry(
                run(2, "bbb", "2026-12-17T10:00:00Z", 1, RunStatus::Completed),
                newest_jobs,
            ),
            entry(
                run(1, "aaa", "2026-12-17T09:00:00Z", 1, RunStatus::Completed),
                previous_jobs,
            ),
        ];
        let Verdict::Red { since, jobs } = judge(&runs) else {
            panic!("expected red");
        };
        assert_eq!(since, "aaa");
        assert!(jobs.contains(&name.to_string()));
        assert!(jobs.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn cancelled_only_run_is_green() {
        let jobs = parse_jobs(CANCELLED).unwrap();
        assert!(jobs.iter().any(|j| j.name == "test (macos-latest)"
            && j.conclusion == Some(Conclusion::Cancelled)
            && j.steps.is_empty()));
        let runs = [entry(
            run(1, "a", "2026-12-18T10:00:00Z", 1, RunStatus::Completed),
            jobs,
        )];
        assert_eq!(judge(&runs), Verdict::Green);
    }

    #[test]
    fn single_failure_is_suspect() {
        let runs = [
            entry(
                run(2, "bbb", "2026-12-17T10:00:00Z", 1, RunStatus::Completed),
                failing("t"),
            ),
            entry(
                run(1, "aaa", "2026-12-17T09:00:00Z", 1, RunStatus::Completed),
                passing("t"),
            ),
        ];
        assert_eq!(
            judge(&runs),
            Verdict::Suspect {
                jobs: vec![SuspectJob {
                    name: "t".into(),
                    sha: "bbb".into()
                }]
            }
        );
    }

    #[test]
    fn failure_on_second_attempt_is_red() {
        let mut rerun = failing("t");
        rerun[0].run_attempt = 2;
        let runs = [entry(
            run(2, "bbb", "2026-12-17T10:00:00Z", 2, RunStatus::Completed),
            rerun,
        )];
        assert_eq!(
            judge(&runs),
            Verdict::Red {
                since: "bbb".into(),
                jobs: vec!["t".into()]
            }
        );
    }

    #[test]
    fn job_left_at_attempt_one_in_a_rerun_run_is_suspect() {
        let runs = [entry(
            run(2, "bbb", "2026-12-17T10:00:00Z", 2, RunStatus::Completed),
            failing("t"),
        )];
        assert!(matches!(judge(&runs), Verdict::Suspect { .. }));
    }

    #[test]
    fn in_progress_run_is_ignored() {
        let runs = [
            entry(
                run(3, "ccc", "2026-12-17T11:00:00Z", 1, RunStatus::InProgress),
                failing("t"),
            ),
            entry(
                run(2, "bbb", "2026-12-17T10:00:00Z", 1, RunStatus::Completed),
                passing("t"),
            ),
        ];
        assert_eq!(judge(&runs), Verdict::Green);
    }

    #[test]
    fn empty_input_is_unknown() {
        assert_eq!(
            judge(&[]),
            Verdict::Unknown("no completed run on main".into())
        );
    }

    #[test]
    fn streak_start_walks_back_through_unbroken_failures() {
        let runs = [
            entry(
                run(4, "d", "2026-12-17T13:00:00Z", 1, RunStatus::Completed),
                failing("t"),
            ),
            entry(
                run(3, "c", "2026-12-17T12:00:00Z", 1, RunStatus::Completed),
                failing("t"),
            ),
            entry(
                run(2, "b", "2026-12-17T11:00:00Z", 1, RunStatus::Completed),
                failing("t"),
            ),
            entry(
                run(1, "a", "2026-12-17T10:00:00Z", 1, RunStatus::Completed),
                passing("t"),
            ),
        ];
        assert_eq!(
            judge(&runs),
            Verdict::Red {
                since: "b".into(),
                jobs: vec!["t".into()]
            }
        );
    }

    #[test]
    fn unparsable_json_is_an_error() {
        assert!(parse_jobs("not json").is_err());
        assert!(parse_runs("{}").is_err());
    }

    #[test]
    fn null_conclusion_and_no_steps_are_not_failed() {
        let json = r#"{"jobs":[{"name":"j","status":"queued","conclusion":null,"run_attempt":1,"steps":[]}]}"#;
        let jobs = parse_jobs(json).unwrap();
        assert!(!jobs[0].failed());
        assert!(!job("j", Some(Conclusion::Failure), 0).failed());
        assert!(!job("j", Some(Conclusion::TimedOut), 2).failed());
    }

    fn env_of(guard_env: Option<&'static str>) -> impl Fn(&str) -> Option<String> {
        move |name| {
            assert_eq!(name, GUARD_ENV);
            guard_env.map(str::to_string)
        }
    }

    #[test]
    fn guard_env_off_beats_machine_on() {
        for word in ["off", "OFF", "0", "False"] {
            let got = guard_setting(&env_of(Some(word)), Some(true));
            assert!(!got.on, "{word}");
            assert_eq!(got.source, GuardSource::Env);
            assert_eq!(got.warning, None);
        }
        let got = guard_setting(&env_of(Some("On")), Some(false));
        assert!(got.on);
        assert_eq!(got.source, GuardSource::Env);
    }

    #[test]
    fn guard_defaults_on_and_machine_false_turns_it_off() {
        let got = guard_setting(&env_of(None), None);
        assert_eq!((got.on, got.source), (true, GuardSource::Default));
        let got = guard_setting(&env_of(None), Some(false));
        assert_eq!((got.on, got.source), (false, GuardSource::MachineToml));
    }

    #[test]
    fn guard_empty_env_is_unset_and_unknown_warns() {
        let got = guard_setting(&env_of(Some("")), Some(false));
        assert_eq!((got.on, got.source), (false, GuardSource::MachineToml));
        assert_eq!(got.warning, None);
        let got = guard_setting(&env_of(Some("maybe")), None);
        assert_eq!((got.on, got.source), (true, GuardSource::Default));
        assert!(got
            .warning
            .unwrap()
            .contains("off, 0, false, on, 1 or true"));
        let got = guard_setting(&env_of(Some("maybe")), Some(false));
        assert_eq!((got.on, got.source), (false, GuardSource::MachineToml));
        assert!(got.warning.is_some());
    }

    #[test]
    fn runs_fixture_parses() {
        let json = include_str!("../../tests/fixtures/main_ci/runs.json");
        assert!(!parse_runs(json).unwrap().is_empty());
    }

    #[test]
    fn github_remotes() {
        let want = Some(("o".to_string(), "r".to_string()));
        assert_eq!(parse_github_remote("https://github.com/o/r"), want);
        assert_eq!(parse_github_remote("https://github.com/o/r.git"), want);
        assert_eq!(parse_github_remote("git@github.com:o/r"), want);
        assert_eq!(parse_github_remote("git@github.com:o/r.git"), want);
        assert_eq!(parse_github_remote("https://gitlab.com/o/r.git"), None);
        assert_eq!(parse_github_remote("git@git.example.com:o/r.git"), None);
        assert_eq!(parse_github_remote("https://github.com/o"), None);
    }

    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    struct Fake {
        runs: Result<Vec<WorkflowRun>, String>,
        jobs: HashMap<u64, Vec<Job>>,
        runs_calls: Cell<usize>,
        job_calls: RefCell<Vec<u64>>,
    }

    impl Fake {
        fn new(runs: Vec<WorkflowRun>, jobs: Vec<(u64, Vec<Job>)>) -> Self {
            Fake {
                runs: Ok(runs),
                jobs: jobs.into_iter().collect(),
                runs_calls: Cell::new(0),
                job_calls: RefCell::default(),
            }
        }
        fn calls(&self) -> usize {
            self.runs_calls.get() + self.job_calls.borrow().len()
        }
    }

    impl CiSource for Fake {
        fn completed_runs(&self, _: &RepoRef) -> Result<Vec<WorkflowRun>, String> {
            self.runs_calls.set(self.runs_calls.get() + 1);
            self.runs.clone()
        }
        fn jobs(&self, _: &RepoRef, run_id: u64) -> Result<Vec<Job>, String> {
            self.job_calls.borrow_mut().push(run_id);
            let missing = || format!("no jobs for {run_id}");
            self.jobs.get(&run_id).cloned().ok_or_else(missing)
        }
        fn open_prs(&self, _: &RepoRef) -> Result<Vec<OpenPr>, String> {
            Ok(Vec::new())
        }
    }

    fn repo() -> RepoRef {
        RepoRef {
            owner: "o".into(),
            name: "r".into(),
            default_branch: "main".into(),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("greenlift-main-ci-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path); // a fresh scratch: absence is fine
        std::fs::create_dir_all(&path).expect("scratch");
        path
    }

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + secs)
    }

    /// `count` runs, ids 1..=count, run `n` created at hour `n`.
    fn history(count: u64, failing_ids: &[u64]) -> Fake {
        let runs = (1..=count)
            .map(|n| {
                run(
                    n,
                    &format!("sha{n}"),
                    &format!("2026-12-17T{n:02}:00:00Z"),
                    1,
                    RunStatus::Completed,
                )
            })
            .collect();
        let jobs = (1..=count)
            .map(|n| {
                let list = if failing_ids.contains(&n) {
                    failing("t")
                } else {
                    passing("t")
                };
                (n, list)
            })
            .collect();
        Fake::new(runs, jobs)
    }

    #[test]
    fn repo_key_is_filesystem_safe() {
        assert_eq!(repo_key(&repo()), "o__r");
        let odd = RepoRef {
            owner: "a/b".into(),
            name: "c d".into(),
            default_branch: "main".into(),
        };
        assert_eq!(repo_key(&odd), "a_b__c_d");
    }

    #[test]
    fn fresh_cache_answers_without_a_source_call() {
        let dir = scratch("fresh");
        let source = history(3, &[]);
        assert_eq!(
            read_verdict(&source, &repo(), &dir, at(0), CacheWrites::Write),
            Verdict::Green
        );
        let calls = source.calls();
        assert!(calls > 0);
        assert_eq!(
            read_verdict(&source, &repo(), &dir, at(299), CacheWrites::Write),
            Verdict::Green
        );
        assert_eq!(source.calls(), calls);
        read_verdict(&source, &repo(), &dir, at(300), CacheWrites::Write);
        assert!(source.calls() > calls);
    }

    #[test]
    fn only_the_newest_two_runs_are_read_when_green() {
        let dir = scratch("two");
        let source = history(5, &[]);
        read_verdict(&source, &repo(), &dir, at(0), CacheWrites::Write);
        let mut read = source.job_calls.borrow().clone();
        read.sort();
        assert_eq!(read, vec![4, 5]);
    }

    #[test]
    fn red_workflow_walks_back_at_most_ten_more() {
        let dir = scratch("walk");
        let all: Vec<u64> = (1..=20).collect();
        let source = history(20, &all);
        let verdict = read_verdict(&source, &repo(), &dir, at(0), CacheWrites::Write);
        assert_eq!(source.job_calls.borrow().len(), 12);
        assert!(matches!(verdict, Verdict::Red { .. }));
    }

    #[test]
    fn completed_run_jobs_are_never_refetched() {
        let dir = scratch("jobs");
        let source = history(3, &[]);
        read_verdict(&source, &repo(), &dir, at(0), CacheWrites::Write);
        assert!(dir.join("jobs/3.json").is_file());
        read_verdict(&source, &repo(), &dir, at(1000), CacheWrites::Write);
        let read = source.job_calls.borrow().clone();
        assert_eq!(read.len(), 2, "{read:?}");
    }

    #[test]
    fn red_since_is_kept_across_refreshes() {
        let dir = scratch("since");
        let source = history(4, &[3, 4]);
        let first = read_verdict(&source, &repo(), &dir, at(0), CacheWrites::Write);
        let red = |since: &str| Verdict::Red {
            since: since.into(),
            jobs: vec!["t".into()],
        };
        assert_eq!(first, red("sha3"));
        // The window moves: run 3 drops out of the list, the streak start with it.
        let mut grown = history(5, &[3, 4, 5]);
        grown.runs.as_mut().unwrap().retain(|r| r.id != 3);
        grown
            .runs
            .as_mut()
            .unwrap()
            .retain(|r| r.id != 2 && r.id != 1);
        let second = read_verdict(&grown, &repo(), &dir, at(400), CacheWrites::Write);
        assert_eq!(second, red("sha3"));
    }

    #[test]
    fn red_since_survives_an_unknown_read_past_the_walk_back() {
        let dir = scratch("unknown-since");
        let all = |count: u64| (1..=count).collect::<Vec<u64>>();
        let first = read_verdict(
            &history(15, &all(15)),
            &repo(),
            &dir,
            at(0),
            CacheWrites::Write,
        );
        let red = |since: &str| Verdict::Red {
            since: since.into(),
            jobs: vec!["t".into()],
        };
        assert_eq!(first, red("sha5"));
        let mut outage = history(0, &[]);
        outage.runs = Err("gh timed out".into());
        let unknown = read_verdict(&outage, &repo(), &dir, at(400), CacheWrites::Write);
        assert!(matches!(unknown, Verdict::Unknown(_)));
        // Five more runs: the walk-back alone would now stop at sha10.
        let later = read_verdict(
            &history(20, &all(20)),
            &repo(),
            &dir,
            at(800),
            CacheWrites::Write,
        );
        assert_eq!(later, red("sha5"));
    }

    #[test]
    fn red_since_is_forgotten_after_green() {
        let dir = scratch("green-since");
        let all = |count: u64| (1..=count).collect::<Vec<u64>>();
        read_verdict(
            &history(15, &all(15)),
            &repo(),
            &dir,
            at(0),
            CacheWrites::Write,
        );
        let green = read_verdict(&history(3, &[]), &repo(), &dir, at(400), CacheWrites::Write);
        assert_eq!(green, Verdict::Green);
        let later = read_verdict(
            &history(20, &all(20)),
            &repo(),
            &dir,
            at(800),
            CacheWrites::Write,
        );
        assert_eq!(
            later,
            Verdict::Red {
                since: "sha10".into(),
                jobs: vec!["t".into()]
            }
        );
    }

    #[test]
    fn dry_run_creates_and_changes_nothing() {
        let dir = scratch("dry");
        let source = history(3, &[]);
        read_verdict(&source, &repo(), &dir, at(0), CacheWrites::ReadOnly);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let before = source.calls();
        read_verdict(&source, &repo(), &dir, at(1), CacheWrites::ReadOnly);
        assert!(source.calls() > before, "nothing is cached on a dry run");
    }

    #[test]
    fn stale_temp_files_are_removed_and_fresh_ones_kept() {
        let dir = scratch("tmp");
        let old = dir.join("old.tmp");
        let young = dir.join("young.tmp");
        std::fs::write(&old, "x").unwrap();
        std::fs::write(&young, "x").unwrap();
        let file = std::fs::File::options().write(true).open(&old).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(7200))
            .unwrap();
        drop(file);
        read_verdict(
            &history(1, &[]),
            &repo(),
            &dir,
            SystemTime::now(),
            CacheWrites::Write,
        );
        assert!(!old.exists());
        assert!(young.exists());
    }

    #[test]
    fn source_error_and_no_run_are_unknown_and_cached() {
        let dir = scratch("unknown");
        let mut source = history(0, &[]);
        source.runs = Err("gh not installed".into());
        let verdict = read_verdict(&source, &repo(), &dir, at(0), CacheWrites::Write);
        assert_eq!(verdict, Verdict::Unknown("gh not installed".into()));
        let calls = source.calls();
        read_verdict(&source, &repo(), &dir, at(10), CacheWrites::Write);
        assert_eq!(source.calls(), calls);

        let empty = history(0, &[]);
        let dir = scratch("empty");
        assert!(matches!(
            read_verdict(&empty, &repo(), &dir, at(0), CacheWrites::Write),
            Verdict::Unknown(_)
        ));
    }

    fn red_since(since: &str) -> Verdict {
        Verdict::Red {
            since: since.into(),
            jobs: vec!["t".into()],
        }
    }

    /// The runs of `history`, ids 1..=6 as workflow "A" and 11..=16 as "B".
    fn two_workflows(failing_ids: &[u64]) -> Fake {
        let mut source = history(6, failing_ids);
        let mut second = history(6, failing_ids);
        let runs = source.runs.as_mut().unwrap();
        for run in runs.iter_mut() {
            run.name = "A".into();
        }
        for mut run in second.runs.unwrap() {
            let id = run.id + 10;
            let jobs = if failing_ids.contains(&id) {
                failing("t")
            } else {
                passing("t")
            };
            source.jobs.insert(id, jobs);
            second.jobs.remove(&run.id);
            run.id = id;
            run.name = "B".into();
            runs.push(run);
        }
        source
    }

    #[test]
    fn a_red_workflow_among_two_walks_back_to_its_streak_start() {
        let dir = scratch("two-walk");
        let source = two_workflows(&[3, 4, 5, 6]);
        let verdict = read_verdict(&source, &repo(), &dir, at(0), CacheWrites::Write);
        assert_eq!(verdict, red_since("sha3"));
    }

    #[test]
    fn an_earlier_walk_back_error_wins_over_a_later_judged_one() {
        let dir = scratch("first-error");
        let mut source = two_workflows(&[3, 4, 5, 6]);
        source.jobs.remove(&2);
        source.jobs.remove(&1);
        source.jobs.remove(&16);
        let verdict = read_verdict(&source, &repo(), &dir, at(0), CacheWrites::ReadOnly);
        assert_eq!(verdict, Verdict::Unknown("no jobs for 2".into()));
    }

    #[test]
    fn the_first_judged_error_in_run_order_is_kept() {
        let dir = scratch("judged-error");
        let mut source = two_workflows(&[]);
        source.jobs.remove(&5);
        source.jobs.remove(&16);
        let verdict = read_verdict(&source, &repo(), &dir, at(0), CacheWrites::ReadOnly);
        assert_eq!(verdict, Verdict::Unknown("no jobs for 5".into()));
    }

    #[test]
    fn a_later_workflow_is_not_walked_back_after_a_failed_read() {
        let dir = scratch("no-later-walk");
        let mut source = two_workflows(&[13, 14, 15, 16]);
        source.jobs.remove(&6);
        read_verdict(&source, &repo(), &dir, at(0), CacheWrites::ReadOnly);
        let mut read = source.job_calls.borrow().clone();
        read.sort_unstable();
        assert_eq!(read, vec![5, 6, 15, 16]);
    }
}
