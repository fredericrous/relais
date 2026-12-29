//! The main-red guard of the drive pass: a ready ticket that touches a
//! repository whose main CI is red waits, one repair ticket is filed per red,
//! and each state change is said once.
//!
//! Main's CI is read through [`MainCi`], so a test stands a fake in beside the
//! fake `Greenlift`. Every wait of the real reader is bounded in `ci_gh.rs`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use greenlift_programme::programme::drive::{
    repair_answer, short_sha, Entry, RepairAnswer, RunSeen, RunState,
};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::launch::{self as session, record};
use greenlift_programme::programme::load::{git_answer, git_output, ProgrammeError};
use greenlift_programme::programme::main_ci::{
    read_verdict_at, repo_key, CacheWrites, RepoRef, Verdict, CACHE_TTL,
};
use greenlift_programme::programme::par::par_map;

use super::super::ci_gh::{repo_ref_for, GhCiSource, RepoRefError};
use super::{alive, run_seen};
use greenlift_programme::programme::main_ci::CiSource;

mod guard;
#[cfg(all(test, unix))]
mod read_tests;

/// A queued marker whose event is not in the store after this long is lost.
const STALE_QUEUED_SECS: i64 = 60 * 60;

/// A red held longer than this is said to be stuck, once.
const STUCK_SECS: i64 = 6 * 60 * 60;

/// Why it stays unknown whether a repair was already made.
#[derive(Debug)]
pub(crate) enum RepairLookUpError {
    /// git did not answer.
    Git(ProgrammeError),
    /// `gh` did not list the open pull requests of `owner/name`.
    Gh {
        owner: String,
        name: String,
        reason: String,
    },
}

impl std::error::Error for RepairLookUpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            // `Display` already says `error`, so the chain goes past it.
            Self::Git(error) => error.source(),
            Self::Gh { .. } => None,
        }
    }
}

impl std::fmt::Display for RepairLookUpError {
    /// One line: `gh`'s stderr may span several.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Git(error) => write!(f, "{error}"),
            Self::Gh { name, reason, .. } => {
                let reason: Vec<&str> = reason.split_whitespace().collect();
                let reason = reason.join(" ");
                write!(f, "could not list open PRs of {name}: {reason}")
            }
        }
    }
}

/// Where the pass reads main's CI and where it finds a repair already made.
pub(crate) trait MainCi {
    /// Main's verdict for the repository checked out at `repo_dir`. With
    /// [`CacheWrites::ReadOnly`] nothing is written anywhere.
    fn verdict(&self, gate: &Gate, repo_dir: &Path, writes: CacheWrites) -> Verdict;

    /// An open ticket in that repository's `docs/programmes/follow-ups/` on
    /// `origin/<default>` whose text names a red job and the `since` sha9,
    /// else an open PR `#<n>` whose title or body does, else `None`. An
    /// error means git or `gh` did not say, which is not `None`.
    fn existing_repair(
        &self,
        gate: &Gate,
        repo_dir: &Path,
        since: &str,
        jobs: &[String],
    ) -> Result<Option<String>, RepairLookUpError>;

    /// Reads ahead the verdicts of the repositories at `repo_dirs`, so that
    /// [`Self::verdict`] answers without waiting on each in turn. A reader
    /// that keeps nothing has nothing to do.
    fn read_ahead(&self, _gate: &Gate, _repo_dirs: &[PathBuf], _writes: CacheWrites) {}

    /// The file-name stem of the repository's shared `.filed` marker.
    fn repo_key(&self, gate: &Gate, repo_dir: &Path) -> Result<String, ProgrammeError>;
}

/// The real reader: `gh`, cached under `<state>/orchestrator/main-ci` and,
/// for as long as the file would answer, in memory.
pub(crate) struct GhMainCi {
    source: GhCiSource,
    cache_dir: PathBuf,
    clock: Box<dyn Fn() -> SystemTime + Send + Sync>,
    /// Each repository's verdict and when `gh` gave it, by [`repo_key`].
    remembered: Mutex<BTreeMap<String, (Verdict, u64)>>,
    /// The repository git named for each directory; never an error.
    named: Mutex<BTreeMap<PathBuf, RepoRef>>,
}

impl GhMainCi {
    /// `interrupted` is polled while a `gh` child runs; true kills the child.
    pub(crate) fn in_state(state_dir: &Path, interrupted: fn() -> bool) -> Self {
        Self {
            source: GhCiSource {
                interrupted,
                ..GhCiSource::default()
            },
            cache_dir: state_dir.join("orchestrator").join("main-ci"),
            clock: Box::new(SystemTime::now),
            remembered: Mutex::default(),
            named: Mutex::default(),
        }
    }

    fn remembered(&self) -> MutexGuard<'_, BTreeMap<String, (Verdict, u64)>> {
        // An insert is the only write, so a poisoned map is still whole.
        self.remembered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// [`repo_ref_for`], asked once per directory.
    fn repo_of(&self, gate: &Gate, repo_dir: &Path) -> Result<RepoRef, RepoRefError> {
        // An insert is the only write, so a poisoned map is still whole.
        let named = || self.named.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(repo) = named().get(repo_dir) {
            return Ok(repo.clone());
        }
        let repo = repo_ref_for(gate, repo_dir)?;
        named().insert(repo_dir.to_path_buf(), repo.clone());
        Ok(repo)
    }

    /// The verdict of `repo`, remembered until [`CACHE_TTL`] after it was
    /// read. Once a signal is pending no read starts.
    fn verdict_of(&self, repo: &RepoRef, writes: CacheWrites) -> Verdict {
        let key = repo_key(repo);
        let now = (self.clock)();
        let now_secs = now
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        if let Some((verdict, read_at)) = self.remembered().get(&key) {
            if *read_at <= now_secs && now_secs - read_at < CACHE_TTL.as_secs() {
                return verdict.clone();
            }
        }
        if (self.source.interrupted)() {
            return Verdict::Unknown("interrupted before the read".to_string());
        }
        let read = read_verdict_at(&self.source, repo, &self.cache_dir, now, writes);
        if let Some(read_at) = read.read_at_secs {
            self.remembered()
                .insert(key, (read.verdict.clone(), read_at));
        }
        read.verdict
    }
}

fn names_the_red(text: &str, since9: &str, jobs: &[String]) -> bool {
    text.contains(since9) && jobs.iter().any(|job| text.contains(job.as_str()))
}

/// The id of an open follow-up ticket on `origin/<branch>` that names a red
/// job and the since sha.
fn open_follow_up(
    gate: &Gate,
    dir: &Path,
    branch: &str,
    since9: &str,
    jobs: &[String],
) -> Result<Option<String>, ProgrammeError> {
    let origin = format!("origin/{branch}");
    // With no such ref there is no ticket; `grep` would call that an error.
    let verify = ["rev-parse", "--verify", "-q", origin.as_str()];
    if git_answer(gate, dir, &verify, 1)?.is_none() {
        return Ok(None);
    }
    let grep = [
        "grep",
        "-l",
        "-F",
        "-e",
        since9,
        origin.as_str(),
        "--",
        "docs/programmes/follow-ups",
    ];
    let Some(listed) = git_answer(gate, dir, &grep, 1)? else {
        return Ok(None);
    };
    for line in listed.lines() {
        let Some(path) = line.strip_prefix(&format!("{origin}:")) else {
            continue;
        };
        let Some(id) = Path::new(path).file_stem() else {
            continue;
        };
        let id = id.to_string_lossy().into_owned();
        if !path.ends_with(".md") || id == "map" {
            continue;
        }
        // A listed path is there, so `show` has no "no".
        let object = format!("{origin}:{path}");
        let text = git_output(gate, dir, &["show", &object])?;
        let open = text.lines().any(|line| line.trim() == "status = \"open\"");
        if open && names_the_red(&text, since9, jobs) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

impl MainCi for GhMainCi {
    fn verdict(&self, gate: &Gate, repo_dir: &Path, writes: CacheWrites) -> Verdict {
        match self.repo_of(gate, repo_dir) {
            Err(reason) => Verdict::Unknown(reason.to_string()),
            Ok(repo) => self.verdict_of(&repo, writes),
        }
    }

    fn read_ahead(&self, gate: &Gate, repo_dirs: &[PathBuf], writes: CacheWrites) {
        // A directory git cannot name is left to `verdict`, which says why.
        // Several maps of one repository name its directory once.
        let dirs: Vec<&PathBuf> = BTreeSet::from_iter(repo_dirs).into_iter().collect();
        let repos: BTreeMap<String, RepoRef> = par_map(&dirs, |dir| self.repo_of(gate, dir).ok())
            .into_iter()
            .flatten()
            .map(|repo| (repo_key(&repo), repo))
            .collect();
        let repos: Vec<RepoRef> = repos.into_values().collect();
        par_map(&repos, |repo| self.verdict_of(repo, writes));
    }

    fn existing_repair(
        &self,
        gate: &Gate,
        repo_dir: &Path,
        since: &str,
        jobs: &[String],
    ) -> Result<Option<String>, RepairLookUpError> {
        let repo = match self.repo_of(gate, repo_dir) {
            Ok(repo) => repo,
            Err(RepoRefError::NotGitHub(_)) => return Ok(None),
            Err(RepoRefError::Git(error)) => return Err(RepairLookUpError::Git(error)),
        };
        let since9 = short_sha(since);
        let follow_up = open_follow_up(gate, repo_dir, &repo.default_branch, &since9, jobs)
            .map_err(RepairLookUpError::Git)?;
        if let Some(id) = follow_up {
            return Ok(Some(id));
        }
        let prs = self
            .source
            .open_prs(&repo)
            .map_err(|reason| RepairLookUpError::Gh {
                owner: repo.owner.clone(),
                name: repo.name.clone(),
                reason,
            })?;
        Ok(prs
            .iter()
            .find(|pr| names_the_red(&format!("{} {}", pr.title, pr.body), &since9, jobs))
            .map(|pr| format!("#{}", pr.number)))
    }

    fn repo_key(&self, gate: &Gate, repo_dir: &Path) -> Result<String, ProgrammeError> {
        match self.repo_of(gate, repo_dir) {
            Ok(repo) => Ok(repo_key(&repo)),
            Err(RepoRefError::NotGitHub(_)) => Ok(repo_dir
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()),
            Err(RepoRefError::Git(error)) => Err(error),
        }
    }
}

/// One ticket as the guard sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GuardTicket {
    /// The names of the repositories it touches, each a directory under the root.
    pub repos: Vec<String>,
    pub repairs_main: bool,
}

/// The guard's wiring in one pass.
#[derive(Clone)]
pub(super) struct Guard<'a> {
    pub ci: &'a dyn MainCi,
    pub env: &'a dyn Fn(&str) -> Option<String>,
    /// machine.toml `[drive] main_red_guard`.
    pub machine: Option<bool>,
    /// The parent of the repositories: `<root>/<name>`.
    pub root: PathBuf,
    pub tickets: BTreeMap<String, GuardTicket>,
    /// Each repository's verdict as this pass read it, by repository name.
    pub reads: RefCell<BTreeMap<String, Verdict>>,
}

/// How a ticket's repositories read to a `HELD wait: main red` event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RedState {
    /// Every repository reads green or suspect.
    Clear,
    /// One reads red.
    Red,
    /// The guard is off, or one repository cannot be read: the backoff rules.
    Unread,
}

/// One red repository, as the summary says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RedRepo {
    pub since: String,
    pub jobs: Vec<String>,
    /// A ticket id, `#<PR>`, `queued` or `would be queued`.
    pub repair: String,
}

/// What the guard did in one pass, for the summary.
#[derive(Debug, Default)]
pub(super) struct MainRedReport {
    pub held_back: Vec<String>,
    pub red: Vec<RedRepo>,
    /// How many tickets were ready before the guard held any back.
    pub ready_before: usize,
}

impl MainRedReport {
    /// The summary when the guard held back every ready ticket: the idle line
    /// and one indented job per line.
    pub(super) fn idle_text(&self) -> Option<String> {
        if self.held_back.is_empty() || self.held_back.len() < self.ready_before {
            return None;
        }
        let lines: Vec<String> = self
            .red
            .iter()
            .map(|repo| {
                let count = repo.jobs.len();
                let noun = if count == 1 { "job" } else { "jobs" };
                let mut text = format!(
                    "idle: main red since {} ({count} {noun}); repair {}",
                    repo.since, repo.repair
                );
                for job in &repo.jobs {
                    text.push_str(&format!("\n  {job}"));
                }
                text
            })
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// The suffix of the pass line when the guard held tickets back.
    pub(super) fn pass_suffix(&self) -> String {
        if self.held_back.is_empty() {
            String::new()
        } else {
            format!(
                "; held back {} for main red: {}",
                self.held_back.len(),
                self.held_back.join(", ")
            )
        }
    }
}

/// The repo-level `.filed` marker: `<queued|filed|reused> <since9> <ref>`.
/// A queued marker's ref is its event key.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Filed {
    state: &'static str,
    since: String,
    reference: String,
}

impl Filed {
    fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let state = match words.next()? {
            "queued" => "queued",
            "filed" => "filed",
            "reused" => "reused",
            _ => return None,
        };
        Some(Self {
            state,
            since: words.next()?.to_string(),
            reference: words.next()?.to_string(),
        })
    }

    fn line(&self) -> String {
        format!("{} {} {}\n", self.state, self.since, self.reference)
    }

    fn said(&self) -> String {
        if self.state == "queued" {
            "queued".to_string()
        } else {
            self.reference.clone()
        }
    }
}

/// Claims `path` with `text`: written to a temp file, then hard-linked into
/// place, which fails when the path exists. True when this call made it.
fn claim_exclusively(path: &Path, text: &str) -> std::io::Result<bool> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    let temp = parent.join(format!(".{name}.{}.claim", std::process::id()));
    std::fs::write(&temp, text)?;
    let linked = std::fs::hard_link(&temp, path);
    let _ = std::fs::remove_file(&temp); // only the staging name; the link is the claim
    match linked {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

/// What reading a `.filed` marker does with one that does not parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unparsable {
    Keep,
    Remove,
}

/// How a repair event's run stands.
enum Outcome {
    Running,
    Done(RepairAnswer),
    /// It ended with anything but a `DONE`: failed, given up or `HELD`.
    Ended,
}

fn outcome_of(entry: &Entry, runs_dir: &Path) -> Outcome {
    if alive(entry) || entry.state == RunState::Pending {
        return Outcome::Running;
    }
    let answer = std::fs::read(record::result_path(runs_dir, &entry.session))
        .ok()
        .and_then(|bytes| session::read_result(&bytes, &entry.session).result);
    match answer {
        Some(text) => repair_answer(&text).map_or(Outcome::Ended, Outcome::Done),
        None if run_seen(entry, runs_dir) == RunSeen::Failed => Outcome::Ended,
        None => Outcome::Running,
    }
}

fn read_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .map(|text| {
            text.lines()
                .filter(|line| !line.trim().is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {

    use super::super::tests::local_fleet;
    use super::super::{Dues, Pass};
    use super::*;
    use crate::cli::programme::drive::{
        next_waits,
        tests::{capacity_answer, start_ready},
        Greenlift, PassBudget, PassDisk, Ran, Ranks, Report, WaitLift,
    };
    use greenlift_programme::programme::drive::Store;
    use greenlift_programme::programme::drive::{Entry, Event, EventKind, RunState};
    use greenlift_programme::programme::launch::record;

    use greenlift_programme::programme::main_ci::{CacheWrites, Verdict};
    use greenlift_programme::programme::model::MapStatus;
    use serde_json::{json, Value};
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    use std::time::SystemTime;

    const SINCE: &str = "0123456789abcdef0123";
    const JOB: &str = "test (windows-latest)";

    fn red(jobs: &[&str]) -> Verdict {
        Verdict::Red {
            since: SINCE.to_string(),
            jobs: jobs.iter().map(|job| job.to_string()).collect(),
        }
    }

    /// A reader that answers fixed verdicts by repository directory name.
    struct FakeCi {
        verdicts: RefCell<BTreeMap<String, Verdict>>,
        repair: RefCell<Option<String>>,
        reads: RefCell<Vec<(String, CacheWrites)>>,
        /// The repositories of each read ahead, and how many verdicts had been
        /// read before it.
        ahead: RefCell<Vec<(Vec<String>, usize)>>,
        repair_asks: Cell<usize>,
        /// What git says instead of answering the repair look-up.
        repair_error: Cell<Option<&'static str>>,
        /// The same for the marker's name.
        key_error: Cell<Option<&'static str>>,
        /// Which read a signal arrives in.
        signal_in: Cell<Option<SignalIn>>,
        signalled: Cell<bool>,
        /// The real reader the repair look-up is handed to, when set.
        look_up: Option<GhMainCi>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum SignalIn {
        Verdict,
        RepairLookUp,
    }

    fn unanswered(detail: &str) -> ProgrammeError {
        ProgrammeError::Git {
            repo: PathBuf::from("alpha"),
            detail: detail.to_string(),
        }
    }

    impl FakeCi {
        fn new(alpha: Verdict) -> Self {
            Self {
                verdicts: RefCell::new(BTreeMap::from([("alpha".to_string(), alpha)])),
                repair: RefCell::new(None),
                reads: RefCell::new(Vec::new()),
                ahead: RefCell::new(Vec::new()),
                repair_asks: Cell::new(0),
                repair_error: Cell::new(None),
                key_error: Cell::new(None),
                signal_in: Cell::new(None),
                signalled: Cell::new(false),
                look_up: None,
            }
        }

        fn set(&self, repo: &str, verdict: Verdict) {
            self.verdicts.borrow_mut().insert(repo.to_string(), verdict);
        }
    }

    impl MainCi for FakeCi {
        fn read_ahead(&self, _: &Gate, repo_dirs: &[PathBuf], _: CacheWrites) {
            let names = repo_dirs
                .iter()
                .map(|dir| dir.file_name().unwrap().to_string_lossy().into_owned());
            self.ahead
                .borrow_mut()
                .push((names.collect(), self.reads.borrow().len()));
        }

        fn verdict(&self, _: &Gate, repo_dir: &Path, writes: CacheWrites) -> Verdict {
            if self.signal_in.get() == Some(SignalIn::Verdict) {
                self.signalled.set(true);
            }
            let name = repo_dir.file_name().unwrap().to_string_lossy().into_owned();
            self.reads.borrow_mut().push((name.clone(), writes));
            self.verdicts
                .borrow()
                .get(&name)
                .cloned()
                .unwrap_or(Verdict::Green)
        }

        fn existing_repair(
            &self,
            gate: &Gate,
            repo_dir: &Path,
            since: &str,
            jobs: &[String],
        ) -> Result<Option<String>, RepairLookUpError> {
            self.repair_asks.set(self.repair_asks.get() + 1);
            if self.signal_in.get() == Some(SignalIn::RepairLookUp) {
                self.signalled.set(true);
            }
            if let Some(real) = &self.look_up {
                return real.existing_repair(gate, repo_dir, since, jobs);
            }
            match self.repair_error.get() {
                Some(detail) => Err(RepairLookUpError::Git(unanswered(detail))),
                None => Ok(self.repair.borrow().clone()),
            }
        }

        fn repo_key(&self, _: &Gate, repo_dir: &Path) -> Result<String, ProgrammeError> {
            match self.key_error.get() {
                Some(detail) => Err(unanswered(detail)),
                None => Ok(repo_dir.file_name().unwrap().to_string_lossy().into_owned()),
            }
        }
    }

    /// Answers capacity, and records every command.
    struct FakeGreenlift(RefCell<Vec<String>>);

    impl Greenlift for FakeGreenlift {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            let stdout = if name == "capacity" {
                capacity_answer(5)
            } else {
                String::new()
            };
            self.0.borrow_mut().push(name);
            Ok(Ran {
                code: 0,
                stdout,
                stderr: String::new(),
            })
        }
    }

    struct Harness {
        dir: greenlift_core::test_support::TempDir,
        ci: FakeCi,
        events: Store,
        env: Option<&'static str>,
        queued: Vec<Event>,
    }

    struct Done {
        ready: Vec<String>,
        held_back: Vec<String>,
        summary: String,
        lines: Vec<String>,
        pending: Vec<Event>,
        drained: bool,
        launch_calls: Vec<String>,
    }

    fn tickets() -> BTreeMap<String, GuardTicket> {
        let one = |repo: &str, repairs_main: bool| GuardTicket {
            repos: vec![repo.to_string()],
            repairs_main,
        };
        BTreeMap::from([
            ("t1".to_string(), one("alpha", false)),
            ("t2".to_string(), one("alpha", false)),
            ("t3".to_string(), one("alpha", true)),
            ("t5".to_string(), one("beta", false)),
        ])
    }

    impl Harness {
        fn new(tag: &str, alpha: Verdict) -> Self {
            Self {
                dir: greenlift_core::test_support::short_temp_dir(tag),
                ci: FakeCi::new(alpha),
                events: Store::default(),
                env: None,
                queued: Vec::new(),
            }
        }

        fn state(&self) -> PathBuf {
            self.dir.to_path_buf()
        }

        fn own(&self) -> PathBuf {
            self.state().join("own")
        }

        fn pass_log(&self) -> String {
            std::fs::read_to_string(self.own().join("pass.log")).unwrap_or_default()
        }

        fn jsonl(&self) -> Vec<Value> {
            std::fs::read_to_string(self.state().join("orchestrator/events.jsonl"))
                .unwrap_or_default()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        }

        fn kinds(&self, kind: &str) -> usize {
            self.jsonl()
                .iter()
                .filter(|line| line["kind"] == kind)
                .count()
        }

        fn filed(&self) -> Option<String> {
            std::fs::read_to_string(self.state().join("orchestrator/main-ci/alpha.filed")).ok()
        }

        fn marker(&self, name: &str) -> Option<String> {
            std::fs::read_to_string(self.own().join(name)).ok()
        }

        fn pass(&mut self, ready: &[&str], dry_run: bool, now: i64) -> Done {
            let env_value = self.env;
            let env = move |name: &str| {
                (name == "GREENLIFT_MAIN_RED_GUARD")
                    .then(|| env_value.map(str::to_string))
                    .flatten()
            };
            let greenlift = FakeGreenlift(RefCell::new(Vec::new()));
            let interrupted = || self.ci.signalled.get();
            let mut report = Report::default();
            let gate = greenlift_programme::programme::gitgate::Gate::new(1);
            let state = self.state();
            let guard = Guard {
                ci: &self.ci,
                env: &env,
                machine: None,
                root: state.join("repos"),
                tickets: tickets(),
                reads: RefCell::new(BTreeMap::new()),
            };
            let mut pass = Pass {
                gate: &gate,
                repo: "alpha".to_string(),
                slug: "p",
                dry_run,
                greenlift: &greenlift,
                reads: Box::new(crate::cli::programme::drive::read::tests::Answered(
                    &greenlift,
                )),
                interrupted: &interrupted,
                state_dir: state.clone(),
                own_dir: state.join("own"),
                store_path: state.join("own/events.json"),
                events: self.events.clone(),
                pass_session: "pass".to_string(),
                dir_arg: "d".to_string(),
                now,
                open: BTreeSet::new(),
                titles: BTreeMap::new(),
                dues: Dues::default(),
                closed: BTreeSet::new(),
                status: Some(MapStatus::Approved),
                anchored: false,
                running: BTreeSet::new(),
                evented: BTreeSet::new(),
                listed: BTreeSet::new(),
                parked: Vec::new(),
                pending: Vec::new(),
                places: super::super::tests::open_places(),
                reserved: Default::default(),
                ready: ready.iter().map(|id| id.to_string()).collect(),
                ranks: Ranks::default(),
                unlaunched: BTreeSet::new(),
                awaiting: std::collections::BTreeMap::new(),
                held_on: Default::default(),
                over: Vec::new(),
                done: BTreeSet::new(),
                launched: 0,
                disk_low: None,
                disk: PassDisk::default(),
                ended: Vec::new(),
                budget: PassBudget::default(),
                main_red: Some(guard),
                cluster: Default::default(),
                api: Default::default(),
                fleet: local_fleet(),
                fleet_rows: Default::default(),
                report: &mut report,
            };
            pass.guard_main_red();
            start_ready(&mut pass).expect("the pass starts");
            pass.add_drained();
            let done = Done {
                ready: pass.ready.clone(),
                held_back: pass.report.main_red.held_back.clone(),
                summary: String::new(),
                lines: Vec::new(),
                pending: pass.pending.clone(),
                drained: pass
                    .pending
                    .iter()
                    .any(|event| event.kind == EventKind::Drained),
                launch_calls: greenlift.0.borrow().clone(),
            };
            let lines = pass.report.lines.clone();
            drop(pass);
            self.queued.extend(
                done.pending
                    .iter()
                    .filter(|event| event.kind == EventKind::MainRed)
                    .cloned(),
            );
            Done {
                summary: report.summary(),
                lines,
                ..done
            }
        }
    }

    fn red_key(ended_before: usize) -> String {
        format!("main_red:alpha:012345678:{ended_before}")
    }

    #[test]
    fn a_red_job_on_main_holds_back_the_launch_and_says_why() {
        let mut harness = Harness::new("mr-block", red(&[JOB]));
        let done = harness.pass(&["t1", "t2"], false, 0);
        assert_eq!(done.ready, Vec::<String>::new());
        assert_eq!(done.held_back, ["t1", "t2"]);
        assert!(
            !done.launch_calls.contains(&"claim".to_string()),
            "{:?}",
            done.launch_calls
        );
        assert_eq!(
            done.summary,
            "idle: main red since 012345678 (1 job); repair queued\n  test (windows-latest)"
        );
        assert!(!done.drained, "a held-back pass is not drained");
        assert_eq!(done.pending.len(), 1);
        assert_eq!(done.pending[0].kind, EventKind::MainRed);
        assert_eq!(done.pending[0].key, red_key(0));
        assert_eq!(done.pending[0].ticket, None);
        assert_eq!(harness.kinds("main_red"), 1);
        let line = &harness.jsonl()[0];
        assert_eq!(line["repo"], "alpha");
        assert_eq!(line["since"], "012345678");
        assert_eq!(line["jobs"], json!([JOB]));
        assert_eq!(line["programme"], "p");
        assert_eq!(
            harness.marker("main_red").as_deref(),
            Some(format!("alpha 012345678 {JOB}\n").as_str())
        );
        assert!(harness
            .pass_log()
            .contains("alpha: main red since 012345678: test (windows-latest)"));
    }

    #[test]
    fn a_green_verdict_launches_and_a_cancelled_only_run_is_green() {
        let mut harness = Harness::new("mr-green", Verdict::Green);
        let done = harness.pass(&["t1", "t2"], false, 0);
        assert_eq!(done.ready, ["t1", "t2"]);
        assert!(done.held_back.is_empty());
        assert!(done.launch_calls.contains(&"claim".to_string()));
        assert!(done.pending.is_empty());
        assert!(harness.jsonl().is_empty());
        assert_eq!(
            harness.ci.reads.borrow().len(),
            1,
            "one read per repo per pass"
        );
    }

    #[test]
    fn the_repair_ticket_goes_first_and_launches_while_red() {
        let mut harness = Harness::new("mr-repair", red(&[JOB]));
        let done = harness.pass(&["t1", "t3", "t5"], false, 0);
        assert_eq!(done.ready, ["t3", "t5"]);
        assert_eq!(done.held_back, ["t1"]);
        assert!(done.launch_calls.contains(&"claim".to_string()));
        assert_eq!(
            done.summary,
            "pass: 2 launched, 0 events, 0 held; held back 1 for main red: t1"
        );
    }

    #[test]
    fn two_jobs_are_counted_and_listed_one_per_line() {
        let mut harness = Harness::new("mr-jobs", red(&["b job", "a job"]));
        let done = harness.pass(&["t1"], false, 0);
        assert_eq!(
            done.summary,
            "idle: main red since 012345678 (2 jobs); repair queued\n  a job\n  b job"
        );
    }

    #[test]
    fn an_unread_main_fails_open_with_one_warning_per_change() {
        let mut harness = Harness::new("mr-unknown", Verdict::Unknown("gh not installed".into()));
        let first = harness.pass(&["t1"], false, 0);
        assert_eq!(first.ready, ["t1"]);
        assert!(first.held_back.is_empty());
        harness.pass(&["t1"], false, 1);
        harness.pass(&["t1"], false, 2);
        let log = harness.pass_log();
        assert_eq!(
            log.matches("main CI unread for alpha: gh not installed")
                .count(),
            1,
            "{log}"
        );
        harness
            .ci
            .set("alpha", Verdict::Unknown("gh timed out".into()));
        harness.pass(&["t1"], false, 3);
        assert_eq!(
            harness
                .pass_log()
                .matches("main CI unread for alpha")
                .count(),
            2
        );
        assert!(harness.queued.is_empty());
        assert!(harness.filed().is_none() && harness.marker("main_red").is_none());
    }

    #[test]
    fn a_pass_reads_its_repositories_ahead_of_the_first_verdict() {
        let mut harness = Harness::new("mr-ahead", Verdict::Green);
        harness.pass(&["t1", "t2", "t5"], false, 0);
        let both = vec!["alpha".to_string(), "beta".to_string()];
        assert_eq!(*harness.ci.ahead.borrow(), [(both, 0)]);
        assert_eq!(harness.ci.reads.borrow().len(), 2);
    }

    #[test]
    fn the_guard_off_reads_nothing_and_launches_onto_red() {
        let mut harness = Harness::new("mr-off", red(&[JOB]));
        harness.env = Some("off");
        let done = harness.pass(&["t1", "t2"], false, 0);
        harness.pass(&["t1", "t2"], false, 1);
        assert_eq!(done.ready, ["t1", "t2"]);
        assert!(harness.ci.reads.borrow().is_empty());
        assert!(harness.ci.ahead.borrow().is_empty());
        assert!(harness.jsonl().is_empty());
        let log = harness.pass_log();
        assert_eq!(log.matches("main-red guard off (env)").count(), 1, "{log}");
        harness.env = None;
        let on = harness.pass(&["t1"], false, 2);
        assert_eq!(on.held_back, ["t1"]);
    }

    #[test]
    fn an_unrecognised_env_value_warns_once_and_leaves_the_guard_on() {
        let mut harness = Harness::new("mr-env", red(&[JOB]));
        harness.env = Some("maybe");
        let done = harness.pass(&["t1"], false, 0);
        harness.pass(&["t1"], false, 1);
        assert_eq!(done.held_back, ["t1"]);
        assert_eq!(harness.pass_log().matches("is not recognised").count(), 1);
    }

    #[test]
    fn three_passes_on_the_same_red_queue_one_event_and_append_one_line() {
        let mut harness = Harness::new("mr-three", red(&[JOB]));
        for now in 0..3 {
            harness.pass(&["t1"], false, now);
        }
        assert_eq!(harness.queued.len(), 1);
        assert_eq!(harness.kinds("main_red"), 1);
        assert_eq!(
            harness.filed().as_deref(),
            Some(format!("queued 012345678 {}\n", red_key(0)).as_str())
        );
        assert_eq!(
            harness.ci.repair_asks.get(),
            1,
            "the marker answers the later passes"
        );
        let again = harness.pass(&["t1"], false, 3);
        assert_eq!(
            again.summary,
            "idle: main red since 012345678 (1 job); repair queued\n  test (windows-latest)"
        );
    }

    #[test]
    fn a_changed_job_set_re_announces_but_files_no_second_repair() {
        let mut harness = Harness::new("mr-jobset", red(&[JOB]));
        harness.pass(&["t1"], false, 0);
        harness.ci.set("alpha", red(&[JOB, "test (macos-latest)"]));
        harness.pass(&["t1"], false, 1);
        assert_eq!(harness.kinds("main_red"), 2);
        assert_eq!(harness.queued.len(), 1);
    }

    #[test]
    fn an_existing_ticket_or_pr_is_reused_and_no_event_is_queued() {
        for reference in ["f12", "#7"] {
            let mut harness = Harness::new("mr-reuse", red(&[JOB]));
            *harness.ci.repair.borrow_mut() = Some(reference.to_string());
            let done = harness.pass(&["t1"], false, 0);
            assert!(done.pending.is_empty(), "{reference}");
            assert_eq!(
                done.summary,
                format!("idle: main red since 012345678 (1 job); repair {reference}\n  {JOB}")
            );
            assert_eq!(
                harness.filed().as_deref(),
                Some(format!("reused 012345678 {reference}\n").as_str())
            );
        }
    }

    #[test]
    fn a_repair_event_that_ended_held_clears_the_marker_and_the_next_red_queues_again() {
        let mut harness = Harness::new("mr-held", red(&[JOB]));
        harness.pass(&["t1"], false, 0);
        let runs = harness.own().join("runs");
        std::fs::create_dir_all(&runs).unwrap();
        let answer = json!({"type": "result", "is_error": false, "session_id": "r1", "result": "HELD wait: next-id"});
        std::fs::write(record::result_path(&runs, "r1"), answer.to_string()).unwrap();
        let mut entry = Entry::pending("r1".into(), EventKind::MainRed, None, 0);
        entry.state = RunState::Started;
        harness.events.events.insert(red_key(0), entry);
        let done = harness.pass(&["t1"], false, 10);
        assert_eq!(done.pending.len(), 1);
        assert_eq!(done.pending[0].key, red_key(1));
        assert_eq!(
            harness.filed().as_deref(),
            Some(format!("queued 012345678 {}\n", red_key(1)).as_str())
        );
    }

    #[test]
    fn a_repair_event_that_answered_done_keeps_the_marker_as_filed() {
        let mut harness = Harness::new("mr-done", red(&[JOB]));
        harness.pass(&["t1"], false, 0);
        let runs = harness.own().join("runs");
        std::fs::create_dir_all(&runs).unwrap();
        let answer =
            json!({"type": "result", "is_error": false, "session_id": "r1", "result": "DONE f224"});
        std::fs::write(record::result_path(&runs, "r1"), answer.to_string()).unwrap();
        let mut entry = Entry::pending("r1".into(), EventKind::MainRed, None, 0);
        entry.state = RunState::Started;
        harness.events.events.insert(red_key(0), entry);
        let done = harness.pass(&["t1"], false, 10);
        assert!(done.pending.is_empty());
        assert_eq!(harness.filed().as_deref(), Some("filed 012345678 f224\n"));
        assert!(done.summary.contains("repair f224"), "{}", done.summary);
    }

    #[test]
    fn a_red_that_turns_unknown_keeps_both_markers_and_queues_nothing() {
        let mut harness = Harness::new("mr-flap", red(&[JOB]));
        harness.pass(&["t1"], false, 0);
        let (filed, marker) = (harness.filed(), harness.marker("main_red"));
        harness
            .ci
            .set("alpha", Verdict::Unknown("gh timed out".into()));
        let done = harness.pass(&["t1"], false, 1);
        assert_eq!(done.ready, ["t1"]);
        assert!(done.pending.is_empty());
        assert_eq!(
            (harness.filed(), harness.marker("main_red")),
            (filed, marker)
        );
        assert_eq!(harness.kinds("main_green"), 0);
        harness.ci.set("alpha", red(&[JOB]));
        let back = harness.pass(&["t1"], false, 2);
        assert!(back.pending.is_empty());
        assert_eq!(harness.kinds("main_red"), 1);
    }

    #[test]
    fn green_after_red_lifts_the_guard_and_drops_both_markers() {
        let mut harness = Harness::new("mr-lift", red(&[JOB]));
        harness.pass(&["t1"], false, 0);
        harness.ci.set("alpha", Verdict::Green);
        let done = harness.pass(&["t1"], false, 1);
        assert_eq!(done.ready, ["t1"]);
        assert!(done.launch_calls.contains(&"claim".to_string()));
        assert_eq!(harness.kinds("main_green"), 1);
        assert!(harness.filed().is_none());
        assert!(harness.marker("main_red").is_none());
        harness.pass(&["t1"], false, 2);
        assert_eq!(harness.kinds("main_green"), 1);
        harness.ci.set("alpha", red(&[JOB]));
        let again = harness.pass(&["t1"], false, 3);
        assert_eq!(again.pending.len(), 1, "a new red files again");
        assert_eq!(harness.kinds("main_red"), 2);
    }

    #[test]
    fn a_suspect_verdict_lifts_the_guard_too() {
        let mut harness = Harness::new("mr-suspect", red(&[JOB]));
        harness.pass(&["t1"], false, 0);
        harness.ci.set(
            "alpha",
            Verdict::Suspect {
                jobs: vec![greenlift_programme::programme::main_ci::SuspectJob {
                    name: JOB.to_string(),
                    sha: SINCE.to_string(),
                }],
            },
        );
        let done = harness.pass(&["t1"], false, 1);
        assert_eq!(done.ready, ["t1"]);
        assert_eq!(harness.kinds("main_green"), 1);
        assert!(harness
            .pass_log()
            .contains("main suspect: test (windows-latest) failed once on 012345678"));
    }

    #[test]
    fn a_red_held_past_six_hours_says_stuck_once() {
        let mut harness = Harness::new("mr-stuck", red(&[JOB]));
        harness.pass(&["t1"], false, 0);
        harness.pass(&["t1"], false, 6 * 3600 - 1);
        assert_eq!(harness.kinds("main_red_stuck"), 0);
        harness.pass(&["t1"], false, 6 * 3600);
        harness.pass(&["t1"], false, 7 * 3600);
        assert_eq!(harness.kinds("main_red_stuck"), 1);
        assert_eq!(harness.kinds("main_red"), 1);
    }

    #[test]
    fn a_dry_run_changes_nothing_on_disk_and_says_it_would_file() {
        let mut harness = Harness::new("mr-dry", red(&[JOB]));
        let done = harness.pass(&["t1", "t2"], true, 0);
        assert!(done.pending.is_empty());
        assert!(
            done.lines
                .contains(&"would file repair ticket for alpha".to_string()),
            "{:?}",
            done.lines
        );
        assert_eq!(
            done.summary,
            "idle: main red since 012345678 (1 job); repair would be queued\n  test (windows-latest)"
        );
        assert_eq!(
            harness.ci.reads.borrow().as_slice(),
            [("alpha".to_string(), CacheWrites::ReadOnly)]
        );
        let entries: Vec<_> = std::fs::read_dir(harness.state()).unwrap().collect();
        assert!(entries.is_empty(), "{entries:?}");
    }

    #[test]
    fn an_unparsable_filed_marker_reads_as_absent() {
        let mut harness = Harness::new("mr-garbage", red(&[JOB]));
        let path = harness.state().join("orchestrator/main-ci/alpha.filed");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        let done = harness.pass(&["t1"], false, 0);
        assert_eq!(done.pending.len(), 1);
        assert!(harness.filed().unwrap().starts_with("queued 012345678"));
    }

    #[test]
    fn a_queued_marker_older_than_an_hour_with_no_event_is_claimed_again() {
        let mut harness = Harness::new("mr-stale", red(&[JOB]));
        let path = harness.state().join("orchestrator/main-ci/alpha.filed");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("queued 012345678 {}\n", red_key(0))).unwrap();
        let written = 1_800_000_000;
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(written))
            .unwrap();
        drop(file);
        let fresh = harness.pass(&["t1"], false, written as i64 + 60);
        assert!(
            fresh.pending.is_empty(),
            "a young marker still holds the red"
        );
        let stale = harness.pass(&["t1"], false, written as i64 + 2 * 3600);
        assert_eq!(stale.pending.len(), 1);
        assert_eq!(stale.pending[0].kind, EventKind::MainRed);
        assert!(
            harness.pass_log().contains("dropped"),
            "{}",
            harness.pass_log()
        );
    }

    #[test]
    fn an_unwritable_marker_directory_queues_nothing_and_says_not_filed() {
        let mut harness = Harness::new("mr-unwritable", red(&[JOB]));
        let blocker = harness.state().join("orchestrator/main-ci");
        std::fs::create_dir_all(blocker.parent().unwrap()).unwrap();
        std::fs::write(&blocker, "a file where the directory belongs").unwrap();
        let done = harness.pass(&["t1"], false, 0);
        assert!(done.pending.is_empty(), "{:?}", done.pending);
        assert!(
            done.summary.contains("repair not filed ("),
            "{}",
            done.summary
        );
        assert!(!done.summary.contains("queued"), "{}", done.summary);
        assert!(harness.pass_log().contains("could not write"));
        assert_eq!(harness.kinds("main_red_repair_failed"), 1);
    }

    /// Whether the harness sets `GREENLIFT_MAIN_RED_GUARD`.
    #[derive(Clone, Copy)]
    enum GuardEnv {
        Unset,
        Off,
    }

    impl Harness {
        /// A pass over the tickets of `tickets()` with one finished event entry
        /// for t1 answering `answer`, started at 0; the decision at `now`.
        fn decision_on(
            &mut self,
            answer: &str,
            waits: u32,
            now: i64,
            guard: GuardEnv,
        ) -> (crate::cli::programme::drive::Decision, u32) {
            let runs = self.own().join("runs");
            std::fs::create_dir_all(&runs).unwrap();
            let body =
                json!({"type": "result", "is_error": false, "session_id": "r1", "result": answer});
            std::fs::write(record::result_path(&runs, "r1"), body.to_string()).unwrap();
            let mut entry = Entry::pending("r1".into(), EventKind::Ended, Some("t1".into()), 0);
            entry.state = RunState::Started;
            entry.waits = waits;
            self.events.events.insert("k".into(), entry);
            let env_value = match guard {
                GuardEnv::Unset => None,
                GuardEnv::Off => Some("off"),
            };
            let env = move |name: &str| {
                (name == "GREENLIFT_MAIN_RED_GUARD")
                    .then(|| env_value.map(str::to_string))
                    .flatten()
            };
            let greenlift = FakeGreenlift(RefCell::new(Vec::new()));
            let interrupted = || false;
            let mut report = Report::default();
            let gate = greenlift_programme::programme::gitgate::Gate::new(1);
            let state = self.state();
            let guard = Guard {
                ci: &self.ci,
                env: &env,
                machine: None,
                root: state.join("repos"),
                tickets: tickets(),
                reads: RefCell::new(BTreeMap::new()),
            };
            let pass = Pass {
                gate: &gate,
                repo: "alpha".to_string(),
                slug: "p",
                dry_run: false,
                greenlift: &greenlift,
                reads: Box::new(crate::cli::programme::drive::read::tests::Answered(
                    &greenlift,
                )),
                interrupted: &interrupted,
                state_dir: state.clone(),
                own_dir: state.join("own"),
                store_path: state.join("own/events.json"),
                events: self.events.clone(),
                pass_session: "pass".to_string(),
                dir_arg: "d".to_string(),
                now,
                open: BTreeSet::new(),
                titles: BTreeMap::new(),
                dues: Dues::default(),
                closed: BTreeSet::new(),
                status: Some(MapStatus::Approved),
                anchored: false,
                running: BTreeSet::new(),
                evented: BTreeSet::new(),
                listed: BTreeSet::new(),
                parked: Vec::new(),
                pending: Vec::new(),
                places: super::super::tests::open_places(),
                reserved: Default::default(),
                ready: Vec::new(),
                ranks: Ranks::default(),
                unlaunched: BTreeSet::new(),
                awaiting: std::collections::BTreeMap::new(),
                held_on: Default::default(),
                over: Vec::new(),
                done: BTreeSet::new(),
                launched: 0,
                disk_low: None,
                disk: PassDisk::default(),
                ended: Vec::new(),
                budget: PassBudget::default(),
                main_red: Some(guard),
                cluster: Default::default(),
                api: Default::default(),
                fleet: local_fleet(),
                fleet_rows: Default::default(),
                report: &mut report,
            };
            let decision = pass.decide("k");
            let waits = next_waits(
                waits,
                decision,
                if pass.main_red_state(Some("t1")) == RedState::Clear {
                    WaitLift::Lifted
                } else {
                    WaitLift::Standing
                },
            );
            (decision, waits)
        }
    }

    #[test]
    fn a_main_red_wait_is_not_due_while_red_however_old() {
        use crate::cli::programme::drive::Decision;
        let mut harness = Harness::new("mr-wait-red", red(&[JOB]));
        let (decision, _) =
            harness.decision_on("HELD wait: main red", 0, 100 * 86400, GuardEnv::Unset);
        assert_eq!(decision, Decision::Skip);
    }

    #[test]
    fn a_main_red_wait_is_due_on_the_first_green_pass_and_waits_stay() {
        use crate::cli::programme::drive::Decision;
        for verdict in [Verdict::Green, Verdict::Suspect { jobs: Vec::new() }] {
            let mut harness = Harness::new("mr-wait-green", verdict);
            let (decision, waits) =
                harness.decision_on("HELD wait: main red", 2, 10, GuardEnv::Unset);
            assert_eq!(decision, Decision::Rerun);
            assert_eq!(waits, 2, "the lifted rerun is not counted");
        }
    }

    #[test]
    fn an_unread_main_or_a_guard_off_falls_back_to_the_backoff() {
        use crate::cli::programme::drive::Decision;
        let mut harness = Harness::new("mr-wait-unknown", Verdict::Unknown("gh".into()));
        let early = harness.decision_on("HELD wait: main red", 0, 10, GuardEnv::Unset);
        assert_eq!(early.0, Decision::Skip);
        let (decision, waits) =
            harness.decision_on("HELD wait: main red", 0, 3600, GuardEnv::Unset);
        assert_eq!((decision, waits), (Decision::Rerun, 1));
        let mut off = Harness::new("mr-wait-off", Verdict::Green);
        assert_eq!(
            off.decision_on("HELD wait: main red", 0, 10, GuardEnv::Off)
                .0,
            Decision::Skip
        );
        assert_eq!(
            off.decision_on("HELD wait: main red", 0, 3600, GuardEnv::Off)
                .0,
            Decision::Rerun
        );
    }

    #[test]
    fn another_wait_keeps_the_backoff_even_on_green() {
        use crate::cli::programme::drive::Decision;
        let mut harness = Harness::new("mr-wait-other", Verdict::Green);
        let (decision, _) = harness.decision_on("HELD wait: CI pending", 0, 10, GuardEnv::Unset);
        assert_eq!(decision, Decision::Skip);
    }

    #[test]
    fn a_look_up_with_no_answer_claims_nothing_and_the_next_pass_looks_again() {
        let mut harness = Harness::new("mr-lookup", red(&[JOB]));
        harness
            .ci
            .repair_error
            .set(Some("git grep -l x: timed out"));
        let first = harness.pass(&["t1"], false, 0);
        assert_eq!(first.held_back, ["t1"]);
        assert!(first.pending.is_empty(), "{:?}", first.pending);
        assert!(harness.filed().is_none());
        assert_eq!(harness.kinds("main_red_repair_failed"), 0);
        let why = "git failed in alpha: git grep -l x: timed out";
        let line = format!("alpha: repair not filed ({why}); the next pass looks again");
        assert!(harness.pass_log().contains(&line), "{}", harness.pass_log());
        let word = "repair not filed (git gave no answer)\n";
        assert!(first.summary.contains(word), "{}", first.summary);
        harness.ci.repair_error.set(None);
        *harness.ci.repair.borrow_mut() = Some("f12".to_string());
        harness.pass(&["t1"], false, 1);
        assert_eq!(harness.filed().as_deref(), Some("reused 012345678 f12\n"));
        assert!(harness.queued.is_empty());
    }

    #[test]
    fn a_marker_name_with_no_answer_claims_nothing_and_the_next_pass_files_once() {
        let mut harness = Harness::new("mr-name", red(&[JOB]));
        harness.ci.key_error.set(Some("timed out"));
        let first = harness.pass(&["t1"], false, 0);
        assert!(first.pending.is_empty());
        assert!(harness.filed().is_none());
        assert_eq!(harness.ci.repair_asks.get(), 0);
        let summary = &first.summary;
        assert!(summary.contains("repair not filed ("), "{summary}");
        harness.ci.key_error.set(None);
        harness.pass(&["t1"], false, 1);
        harness.pass(&["t1"], false, 2);
        assert_eq!(harness.queued.len(), 1);
    }

    #[test]
    fn a_green_main_with_an_unreadable_marker_name_keeps_the_marker_for_later() {
        let mut harness = Harness::new("mr-green-name", red(&[JOB]));
        harness.pass(&["t1"], false, 0);
        harness.ci.set("alpha", Verdict::Green);
        harness.ci.key_error.set(Some("timed out"));
        harness.pass(&["t1"], false, 1);
        assert!(harness.filed().is_some());
        harness.ci.key_error.set(None);
        harness.pass(&["t1"], false, 2);
        assert!(harness.filed().is_none());
    }

    #[test]
    fn a_dry_run_with_no_answer_does_not_say_it_would_file() {
        let mut harness = Harness::new("mr-dry-error", red(&[JOB]));
        harness.ci.repair_error.set(Some("timed out"));
        let done = harness.pass(&["t1"], true, 0);
        let would = done.lines.iter().any(|line| line.contains("would file"));
        assert!(!would, "{:?}", done.lines);
        let summary = &done.summary;
        assert!(summary.contains("repair not filed ("), "{summary}");
        let entries: Vec<_> = std::fs::read_dir(harness.state()).unwrap().collect();
        assert!(entries.is_empty(), "{entries:?}");
    }

    #[test]
    fn a_signal_in_the_verdict_read_writes_nothing() {
        for verdict in [red(&[JOB]), Verdict::Unknown("gh interrupted".into())] {
            let mut harness = Harness::new("mr-signal", verdict);
            harness.ci.signal_in.set(Some(SignalIn::Verdict));
            let done = harness.pass(&["t1"], false, 0);
            assert!(done.pending.is_empty());
            assert!(harness.jsonl().is_empty());
            for name in ["main_red", "main_ci_unread"] {
                assert_eq!(harness.marker(name), None, "{name}");
            }
            assert!(!harness.state().join("orchestrator/main-ci").exists());
        }
    }

    #[test]
    fn a_signal_in_the_repair_look_up_claims_no_marker_and_queues_nothing() {
        let mut harness = Harness::new("mr-signal-late", red(&[JOB]));
        harness.ci.signal_in.set(Some(SignalIn::RepairLookUp));
        let done = harness.pass(&["t1"], false, 0);
        assert_eq!(harness.ci.repair_asks.get(), 1);
        assert!(done.pending.is_empty());
        assert!(harness.filed().is_none());
    }

    /// Writes `script` as the `gh` shim of `dir`.
    #[cfg(unix)]
    fn gh_shim(dir: &Path, script: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("gh");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// A harness on a red alpha whose repair look-up is a real reader, with
    /// `script` as its `gh` and `wall` seconds for each child.
    #[cfg(unix)]
    fn harness_listing_with(tag: &str, script: &str, wall: u64) -> Harness {
        let mut harness = Harness::new(tag, red(&[JOB]));
        let checkout = harness.state().join("repos/alpha");
        std::fs::create_dir_all(&checkout).unwrap();
        for args in [
            &["init", "-q"][..],
            &["remote", "add", "origin", "git@github.com:o/r.git"],
        ] {
            let status = greenlift_core::git::git_command(&checkout)
                .args(args)
                .status()
                .unwrap();
            assert!(status.success(), "{args:?}");
        }
        let mut real = GhMainCi::in_state(&harness.state(), || false);
        real.source.program = gh_shim(&harness.state(), script);
        real.source.timeout = std::time::Duration::from_secs(wall);
        harness.ci.look_up = Some(real);
        harness
    }

    #[cfg(unix)]
    #[test]
    fn an_unlisted_pr_list_files_nothing_and_the_next_pass_looks_again() {
        let cases = [
            (
                "mr-gh-fail",
                "printf 'boom\\n   again\\n' >&2\nexit 1",
                30,
                "failed: boom again)",
            ),
            (
                "mr-gh-held",
                "sleep 30 &\necho '[]'",
                2,
                "timed out after 2s)",
            ),
            (
                "mr-gh-held-out",
                "sleep 30 2>/dev/null &",
                2,
                "timed out after 2s)",
            ),
            ("mr-gh-json", "echo '{'", 30, "unparsable pull request JSON"),
        ];
        for (tag, script, wall, reason) in cases {
            let mut harness = harness_listing_with(tag, script, wall);
            let started = std::time::Instant::now();
            let first = harness.pass(&["t1"], false, 0);
            let took = started.elapsed();
            assert!(took.as_secs() < 20, "{tag}: {took:?}");
            assert_eq!(first.held_back, ["t1"], "{tag}");
            assert!(first.pending.is_empty(), "{tag}: {:?}", first.pending);
            assert_eq!(harness.filed(), None, "{tag}");
            let word = "repair not filed (open PRs not listed)\n";
            assert!(first.summary.contains(word), "{tag}: {}", first.summary);
            let log = harness.pass_log();
            let said: Vec<&str> = log
                .lines()
                .filter(|line| line.contains("the next pass looks again"))
                .collect();
            assert_eq!(said.len(), 1, "{tag}: {log}");
            let head = "alpha: repair not filed (could not list open PRs of r: ";
            assert!(said[0].contains(head), "{tag}: {log}");
            assert!(said[0].contains(reason), "{tag}: {log}");
            let check = "; the next pass looks again; check: gh pr list --repo o/r \
                         --state open --limit 1000 --json number,title,body,files";
            assert!(said[0].ends_with(check), "{tag}: {log}");

            gh_shim(&harness.state(), "echo '[]'");
            // The short wall is for the cases above; a loaded host gets long.
            let real = harness.ci.look_up.as_mut().unwrap();
            real.source.timeout = std::time::Duration::from_secs(60);
            harness.pass(&["t1"], false, 1);
            harness.pass(&["t1"], false, 2);
            assert_eq!(harness.queued.len(), 1, "{tag}");
            assert!(harness.filed().unwrap().starts_with("queued "), "{tag}");
        }
    }

    #[test]
    fn a_signal_in_a_look_up_that_errors_says_interrupted_and_logs_nothing() {
        let mut harness = Harness::new("mr-signal-error", red(&[JOB]));
        harness.ci.repair_error.set(Some("timed out"));
        harness.ci.signal_in.set(Some(SignalIn::RepairLookUp));
        let done = harness.pass(&["t1"], false, 0);
        let word = "repair not filed (interrupted)";
        assert!(done.summary.contains(word), "{}", done.summary);
        assert!(!harness.pass_log().contains("repair not filed"));
        assert!(harness.filed().is_none());
        assert!(done.pending.is_empty());
    }

    fn origin_repo(tag: &str, remote: Option<&str>) -> greenlift_core::test_support::TempDir {
        let dir = greenlift_core::test_support::short_temp_dir(tag);
        let git = |args: &[&str]| {
            let status = greenlift_core::git::git_command(&dir)
                .args(args)
                .status()
                .unwrap();
            assert!(status.success(), "{args:?}");
        };
        git(&["init", "-q"]);
        if let Some(url) = remote {
            git(&["remote", "add", "origin", url]);
        }
        dir
    }

    #[test]
    fn a_missing_origin_branch_is_no_ticket() {
        let dir = origin_repo("mr-no-ref", Some("git@github.com:o/r.git"));
        let found = open_follow_up(&Gate::new(1), &dir, "main", "012345678", &[]);
        assert_eq!(found.unwrap(), None);
    }

    #[test]
    fn no_origin_remote_is_an_answer_for_the_name_and_the_repair() {
        let dir = origin_repo("mr-no-origin", None);
        let ci = GhMainCi::in_state(&dir, || false);
        let gate = Gate::new(1);
        let verdict = ci.verdict(&gate, &dir, CacheWrites::ReadOnly);
        assert!(
            matches!(&verdict, Verdict::Unknown(why) if why.contains("has no origin")),
            "{verdict:?}"
        );
        assert_eq!(ci.existing_repair(&gate, &dir, SINCE, &[]).unwrap(), None);
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(ci.repo_key(&gate, &dir).unwrap(), name);
    }

    #[test]
    fn an_origin_read_on_a_spent_gate_is_unknown_with_gits_error() {
        let dir = origin_repo("mr-spent", Some("git@github.com:o/r.git"));
        let ci = GhMainCi::in_state(&dir, || false);
        let gate = Gate::new(1).budgeted(std::time::Duration::ZERO);
        let verdict = ci.verdict(&gate, &dir, CacheWrites::ReadOnly);
        assert!(
            matches!(&verdict, Verdict::Unknown(why)
                if why.contains("git remote get-url origin: out of time")),
            "{verdict:?}"
        );
        assert!(ci.repo_key(&gate, &dir).unwrap_err().is_out_of_time());
    }

    #[test]
    fn the_filed_marker_is_claimed_once() {
        let dir = greenlift_core::test_support::short_temp_dir("mr-claim");
        let path = dir.to_path_buf().join("x.filed");
        assert!(claim_exclusively(&path, "queued a b\n").unwrap());
        assert!(!claim_exclusively(&path, "reused a c\n").unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "queued a b\n");
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert_eq!(left.len(), 1, "no staging file is left");
    }
}
