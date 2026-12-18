//! Pure judgement of main's CI health, per job and never from a run's
//! conclusion. Reading `gh` output is the caller's job through [`CiSource`];
//! nothing here performs I/O.

use serde::Deserialize;
use std::collections::BTreeMap;

/// The environment variable that overrides the main-red guard.
pub const GUARD_ENV: &str = "RELAIS_MAIN_RED_GUARD";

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

/// Resolve the guard: `RELAIS_MAIN_RED_GUARD`, then machine.toml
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

/// One workflow run from `actions/runs` (`workflow_runs` array).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WorkflowRun {
    pub id: u64,
    /// The workflow's name.
    pub name: String,
    pub head_sha: String,
    pub run_attempt: u32,
    pub status: String,
    pub conclusion: Option<String>,
    pub created_at: String,
}

/// One step of a job.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Step {
    pub status: String,
    #[serde(default)]
    pub conclusion: Option<String>,
}

/// One job from `runs/<id>/jobs` (`jobs` array).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Job {
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub run_attempt: u32,
    #[serde(default)]
    pub steps: Vec<Step>,
}

impl Job {
    /// Failed means conclusion `failure` with at least one step that ran to
    /// completion; a cancelled, skipped or never-started job is not a failure.
    pub fn failed(&self) -> bool {
        self.conclusion.as_deref() == Some("failure")
            && self.steps.iter().any(|step| step.status == "completed")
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
    for run in runs.iter().filter(|run| run.run.status == "completed") {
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

#[cfg(test)]
mod tests {
    use super::*;

    const NEWEST: &str = include_str!("../../tests/fixtures/main_ci/jobs-50051335996.json");
    const PREVIOUS: &str = include_str!("../../tests/fixtures/main_ci/jobs-50043086753.json");
    const CANCELLED: &str = include_str!("../../tests/fixtures/main_ci/jobs-50294031023.json");

    fn run(id: u64, sha: &str, created: &str, attempt: u32, status: &str) -> WorkflowRun {
        WorkflowRun {
            id,
            name: "CI".into(),
            head_sha: sha.into(),
            run_attempt: attempt,
            status: status.into(),
            conclusion: None,
            created_at: created.into(),
        }
    }

    fn job(name: &str, conclusion: Option<&str>, steps: usize) -> Job {
        Job {
            name: name.into(),
            status: "completed".into(),
            conclusion: conclusion.map(String::from),
            run_attempt: 1,
            steps: (0..steps)
                .map(|_| Step {
                    status: "completed".into(),
                    conclusion: None,
                })
                .collect(),
        }
    }

    fn failing(name: &str) -> Vec<Job> {
        vec![job(name, Some("failure"), 3)]
    }

    fn passing(name: &str) -> Vec<Job> {
        vec![job(name, Some("success"), 3)]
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
                run(2, "bbb", "2026-12-17T10:00:00Z", 1, "completed"),
                newest_jobs,
            ),
            entry(
                run(1, "aaa", "2026-12-17T09:00:00Z", 1, "completed"),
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
            && j.conclusion.as_deref() == Some("cancelled")
            && j.steps.is_empty()));
        let runs = [entry(
            run(1, "a", "2026-12-18T10:00:00Z", 1, "completed"),
            jobs,
        )];
        assert_eq!(judge(&runs), Verdict::Green);
    }

    #[test]
    fn single_failure_is_suspect() {
        let runs = [
            entry(
                run(2, "bbb", "2026-12-17T10:00:00Z", 1, "completed"),
                failing("t"),
            ),
            entry(
                run(1, "aaa", "2026-12-17T09:00:00Z", 1, "completed"),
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
            run(2, "bbb", "2026-12-17T10:00:00Z", 2, "completed"),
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
            run(2, "bbb", "2026-12-17T10:00:00Z", 2, "completed"),
            failing("t"),
        )];
        assert!(matches!(judge(&runs), Verdict::Suspect { .. }));
    }

    #[test]
    fn in_progress_run_is_ignored() {
        let runs = [
            entry(
                run(3, "ccc", "2026-12-17T11:00:00Z", 1, "in_progress"),
                failing("t"),
            ),
            entry(
                run(2, "bbb", "2026-12-17T10:00:00Z", 1, "completed"),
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
                run(4, "d", "2026-12-17T13:00:00Z", 1, "completed"),
                failing("t"),
            ),
            entry(
                run(3, "c", "2026-12-17T12:00:00Z", 1, "completed"),
                failing("t"),
            ),
            entry(
                run(2, "b", "2026-12-17T11:00:00Z", 1, "completed"),
                failing("t"),
            ),
            entry(
                run(1, "a", "2026-12-17T10:00:00Z", 1, "completed"),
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
        assert!(!job("j", Some("failure"), 0).failed());
        assert!(!job("j", Some("timed_out"), 2).failed());
    }

    fn env_of(value: Option<&'static str>) -> impl Fn(&str) -> Option<String> {
        move |name| {
            assert_eq!(name, GUARD_ENV);
            value.map(str::to_string)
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
}
