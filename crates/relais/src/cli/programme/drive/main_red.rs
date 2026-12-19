//! The main-red guard of the drive pass: a ready ticket that touches a
//! repository whose main CI is red waits, one repair ticket is filed per red,
//! and each state change is said once.
//!
//! Main's CI is read through [`MainCi`], so a test stands a fake in beside the
//! fake `Relais`. Every wait of the real reader is bounded in `ci_gh.rs`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use greenlift_programme::programme::drive::{
    main_red_detail, main_red_key, main_red_prefix, repair_answer, short_sha, Entry, Event,
    EventKind, MainRedNote, RedMain, RepairAnswer, RunSeen, RunState,
};
use greenlift_programme::programme::launch::{self as session, record};
use greenlift_programme::programme::load::{origin_project_mode, ProjectMode};
use greenlift_programme::programme::main_ci::{
    guard_setting, read_verdict, repo_key, CacheWrites, GuardSource, Verdict,
};
use serde_json::{json, Value};

use super::super::ci_gh::{repo_ref_for, GhCiSource};
use super::{alive, pass_log, run_seen, Pass};
use greenlift_programme::programme::main_ci::CiSource;

/// A queued marker whose event is not in the store after this long is lost.
const STALE_QUEUED_SECS: i64 = 60 * 60;

/// A red held longer than this is said to be stuck, once.
const STUCK_SECS: i64 = 6 * 60 * 60;

/// Where the pass reads main's CI and where it finds a repair already made.
pub(crate) trait MainCi {
    /// Main's verdict for the repository checked out at `repo_dir`. With
    /// [`CacheWrites::ReadOnly`] nothing is written anywhere.
    fn verdict(&self, repo_dir: &Path, writes: CacheWrites) -> Verdict;

    /// An open ticket in that repository's `docs/programmes/follow-ups/` on
    /// `origin/<default>` whose text names a red job and the `since` sha9,
    /// else an open PR `#<n>` whose title or body does, else `None`.
    fn existing_repair(&self, repo_dir: &Path, since: &str, jobs: &[String]) -> Option<String>;

    /// The file-name stem of the repository's shared `.filed` marker.
    fn repo_key(&self, repo_dir: &Path) -> String {
        let name = repo_dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        name.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    }
}

/// The real reader: `gh`, cached under `<state>/orchestrator/main-ci`.
pub(crate) struct GhMainCi {
    source: GhCiSource,
    cache_dir: PathBuf,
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
        }
    }
}

fn names_the_red(text: &str, since9: &str, jobs: &[String]) -> bool {
    text.contains(since9) && jobs.iter().any(|job| text.contains(job.as_str()))
}

fn git_text(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The id of an open follow-up ticket on `origin/<branch>` that names a red
/// job and the since sha.
fn open_follow_up(dir: &Path, branch: &str, since9: &str, jobs: &[String]) -> Option<String> {
    let origin = format!("origin/{branch}");
    let listed = git_text(
        dir,
        &[
            "grep",
            "-l",
            "-F",
            "-e",
            since9,
            &origin,
            "--",
            "docs/programmes/follow-ups",
        ],
    )?;
    listed.lines().find_map(|line| {
        let path = line.strip_prefix(&format!("{origin}:"))?;
        let id = Path::new(path).file_stem()?.to_string_lossy().into_owned();
        if !path.ends_with(".md") || id == "map" {
            return None;
        }
        let text = git_text(dir, &["show", &format!("{origin}:{path}")])?;
        let open = text.lines().any(|line| line.trim() == "status = \"open\"");
        (open && names_the_red(&text, since9, jobs)).then_some(id)
    })
}

impl MainCi for GhMainCi {
    fn verdict(&self, repo_dir: &Path, writes: CacheWrites) -> Verdict {
        match repo_ref_for(repo_dir) {
            Err(reason) => Verdict::Unknown(reason),
            Ok(repo) => read_verdict(
                &self.source,
                &repo,
                &self.cache_dir,
                SystemTime::now(),
                writes,
            ),
        }
    }

    fn existing_repair(&self, repo_dir: &Path, since: &str, jobs: &[String]) -> Option<String> {
        let repo = repo_ref_for(repo_dir).ok()?;
        let since9 = short_sha(since);
        if let Some(id) = open_follow_up(repo_dir, &repo.default_branch, &since9, jobs) {
            return Some(id);
        }
        match self.source.open_prs(&repo) {
            Ok(prs) => prs
                .iter()
                .find(|pr| names_the_red(&format!("{} {}", pr.title, pr.body), &since9, jobs))
                .map(|pr| format!("#{}", pr.number)),
            Err(reason) => {
                eprintln!("relais: could not list open PRs of {}: {reason}", repo.name);
                None
            }
        }
    }

    fn repo_key(&self, repo_dir: &Path) -> String {
        repo_ref_for(repo_dir).map_or_else(
            |_| {
                repo_dir
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            },
            |repo| repo_key(&repo),
        )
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

impl Pass<'_> {
    /// The marker as it parses; an empty or unparsable one reads as absent,
    /// and is removed under [`Unparsable::Remove`] so it can be claimed. A
    /// failed removal is said, never dropped.
    fn read_filed(&self, path: &Path, unparsable: Unparsable) -> Option<Filed> {
        let text = std::fs::read_to_string(path).ok()?;
        let parsed = Filed::parse(&text);
        if parsed.is_none() && unparsable == Unparsable::Remove {
            if let Err(error) = std::fs::remove_file(path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    self.announce(&format!("could not remove {}: {error}", path.display()));
                }
            }
        }
        parsed
    }

    /// Whether a read may touch the cache: not on a dry run.
    fn cache_writes(&self) -> CacheWrites {
        if self.dry_run {
            CacheWrites::ReadOnly
        } else {
            CacheWrites::Write
        }
    }

    fn guard_dir(&self) -> PathBuf {
        self.state_dir.join("orchestrator").join("main-ci")
    }

    /// Says `line` on stderr and in `pass.log`; a dry run writes no log line.
    fn announce(&self, line: &str) {
        eprintln!("relais: {}: {line}", self.slug);
        if !self.dry_run {
            if let Err(error) = pass_log(&self.own_dir, line) {
                eprintln!("relais: {}: could not write pass.log: {error}", self.slug);
            }
        }
    }

    /// What marker file `name` of the programme holds for `repo`.
    fn marker_of(&self, name: &str, repo: &str) -> Option<String> {
        read_lines(&self.own_dir.join(name))
            .into_iter()
            .find_map(|line| {
                let (head, rest) = line.split_once(' ')?;
                (head == repo).then(|| rest.to_string())
            })
    }

    /// Sets what marker `name` holds for `repo`, `None` dropping it; a dry
    /// run writes nothing. The file is removed when no line is left.
    fn set_marker(&self, name: &str, repo: &str, state: Option<&str>) {
        if self.dry_run {
            return;
        }
        let path = self.own_dir.join(name);
        let mut lines: Vec<String> = read_lines(&path)
            .into_iter()
            .filter(|line| line.split_once(' ').is_none_or(|(head, _)| head != repo))
            .collect();
        if let Some(state) = state {
            lines.push(format!("{repo} {state}"));
        }
        lines.sort();
        let written = if lines.is_empty() {
            match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        } else {
            std::fs::create_dir_all(&self.own_dir).and_then(|()| {
                greenlift_core::fsutil::write_atomic(&path, &format!("{}\n", lines.join("\n")))
            })
        };
        if let Err(error) = written {
            eprintln!(
                "relais: {}: could not write {}: {error}",
                self.slug,
                path.display()
            );
        }
    }

    /// Says `line` once per change of `state` under marker `name` for `repo`.
    fn say_once(&self, name: &str, repo: &str, state: Option<&str>, line: Option<&str>) {
        if self.marker_of(name, repo).as_deref() == state {
            return;
        }
        if let Some(line) = line {
            self.announce(line);
        }
        self.set_marker(name, repo, state);
    }

    /// Appends one line to `events.jsonl`; true when it is on disk, or a dry
    /// run, which writes none.
    fn append_guard_event(&self, kind: &str, repo: &str, more: Value) -> bool {
        if self.dry_run {
            return true;
        }
        let mut line = json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": kind,
            "repo": repo,
            "programme": self.slug,
        });
        if let (Some(object), Some(extra)) = (line.as_object_mut(), more.as_object()) {
            object.extend(extra.clone());
        }
        match greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("relais: {}: could not append {kind}: {error}", self.slug);
                false
            }
        }
    }

    /// The guard step: reads main's CI for every repository a ready ticket
    /// touches, holds back what touches a red one, moves repair tickets to
    /// the front, and files one repair per red.
    pub(super) fn guard_main_red(&mut self) {
        let Some(guard) = self.main_red.clone() else {
            return;
        };
        let setting = guard_setting(guard.env, guard.machine);
        match &setting.warning {
            Some(warning) => self.say_once("main_red_env", "env", Some(warning), Some(warning)),
            None => self.set_marker("main_red_env", "env", None),
        }
        if !setting.on {
            let source = match setting.source {
                GuardSource::Env => "env",
                GuardSource::MachineToml => "machine.toml",
                GuardSource::Default => "default",
            };
            let line = format!("main-red guard off ({source})");
            self.say_once("main_red_off", "guard", Some(source), Some(&line));
            return;
        }
        self.set_marker("main_red_off", "guard", None);
        self.report.main_red.ready_before = self.ready.len();

        let mut repos: Vec<String> = Vec::new();
        for id in &self.ready {
            for repo in guard.tickets.get(id).map_or(&[][..], |t| &t.repos[..]) {
                if !repos.contains(repo) {
                    repos.push(repo.clone());
                }
            }
        }
        let mut red: BTreeSet<String> = BTreeSet::new();
        for repo in &repos {
            let dir = guard.root.join(repo);
            let verdict = guard.ci.verdict(&dir, self.cache_writes());
            guard
                .reads
                .borrow_mut()
                .insert(repo.clone(), verdict.clone());
            match verdict {
                Verdict::Red { since, jobs } => {
                    let line = self.on_red(&guard, repo, &dir, &since, &jobs);
                    self.report.main_red.red.push(line);
                    red.insert(repo.clone());
                }
                Verdict::Green => self.on_clear(&guard, repo, &dir, &[]),
                Verdict::Suspect { jobs } => {
                    let said: Vec<String> = jobs
                        .iter()
                        .map(|job| format!("{} failed once on {}", job.name, short_sha(&job.sha)))
                        .collect();
                    self.on_clear(&guard, repo, &dir, &said);
                }
                // Unknown never touches the red markers: an outage re-files nothing.
                Verdict::Unknown(reason) => {
                    let line = format!("main CI unread for {repo}: {reason}");
                    self.say_once("main_ci_unread", repo, Some(&reason), Some(&line));
                }
            }
        }
        if red.is_empty() {
            return;
        }

        let mut front = Vec::new();
        let mut rest = Vec::new();
        for id in std::mem::take(&mut self.ready) {
            let ticket = guard.tickets.get(&id);
            if ticket.is_some_and(|t| t.repairs_main) {
                front.push(id);
            } else if ticket.is_some_and(|t| t.repos.iter().any(|r| red.contains(r))) {
                self.report.main_red.held_back.push(id);
            } else {
                rest.push(id);
            }
        }
        front.extend(rest);
        self.ready = front;
    }

    /// Main's verdict for `repo` as this pass read it, read now when no
    /// ticket of the ready set touched it. `None` when the guard is off.
    fn repo_verdict(&self, guard: &Guard<'_>, repo: &str) -> Option<Verdict> {
        if !guard_setting(guard.env, guard.machine).on {
            return None;
        }
        if let Some(read) = guard.reads.borrow().get(repo) {
            return Some(read.clone());
        }
        let verdict = guard
            .ci
            .verdict(&guard.root.join(repo), self.cache_writes());
        guard
            .reads
            .borrow_mut()
            .insert(repo.to_string(), verdict.clone());
        Some(verdict)
    }

    /// The verdicts of every repository `ticket` touches; `None` when the
    /// guard is off or the ticket is unknown to it.
    fn ticket_verdicts(&self, ticket: &str) -> Option<Vec<(String, Verdict)>> {
        let guard = self.main_red.as_ref()?;
        let repos = &guard.tickets.get(ticket)?.repos;
        repos
            .iter()
            .map(|repo| Some((repo.clone(), self.repo_verdict(guard, repo)?)))
            .collect()
    }

    /// How the repositories of `ticket` read for a `HELD wait: main red`.
    pub(super) fn main_red_state(&self, ticket: Option<&str>) -> RedState {
        let Some(verdicts) = ticket.and_then(|id| self.ticket_verdicts(id)) else {
            return RedState::Unread;
        };
        if verdicts.is_empty() {
            return RedState::Unread;
        }
        if verdicts
            .iter()
            .any(|(_, verdict)| matches!(verdict, Verdict::Red { .. }))
        {
            RedState::Red
        } else if verdicts
            .iter()
            .any(|(_, verdict)| matches!(verdict, Verdict::Unknown(_)))
        {
            RedState::Unread
        } else {
            RedState::Clear
        }
    }

    /// The note a held or ended event's brief carries while a repository of
    /// its ticket reads red; `None` when none does. The mode is the
    /// strictest of the ticket's repositories: any mode but rnd wins.
    pub(super) fn main_red_note(&self, ticket: Option<&str>) -> Option<MainRedNote> {
        let id = ticket?;
        let guard = self.main_red.as_ref()?;
        let verdicts = self.ticket_verdicts(id)?;
        let reds: Vec<RedMain> = verdicts
            .iter()
            .filter_map(|(_, verdict)| match verdict {
                Verdict::Red { since, jobs } => {
                    let mut jobs = jobs.clone();
                    jobs.sort();
                    Some(RedMain {
                        since9: short_sha(since),
                        jobs,
                    })
                }
                Verdict::Green | Verdict::Suspect { .. } | Verdict::Unknown(_) => None,
            })
            .collect();
        if reds.is_empty() {
            return None;
        }
        let rnd = verdicts.iter().all(|(repo, _)| {
            origin_project_mode(self.gate, &guard.root.join(repo)) == ProjectMode::Rnd
        });
        Some(MainRedNote { reds, rnd })
    }

    /// A repository that reads red: the once-per-change report, the stuck
    /// line, and the repair. Returns the repository's summary entry.
    fn on_red(
        &mut self,
        guard: &Guard<'_>,
        repo: &str,
        dir: &Path,
        since: &str,
        jobs: &[String],
    ) -> RedRepo {
        let since9 = short_sha(since);
        let mut jobs = jobs.to_vec();
        jobs.sort();
        self.set_marker("main_ci_unread", repo, None);
        let state = format!("{since9} {}", jobs.join(", "));
        if self.marker_of("main_red", repo).as_deref() != Some(state.as_str()) {
            self.announce(&format!(
                "{repo}: main red since {since9}: {}",
                jobs.join(", ")
            ));
            let event = json!({"since": since9, "jobs": jobs});
            if self.append_guard_event("main_red", repo, event) {
                self.set_marker("main_red", repo, Some(&state));
            }
        }
        self.note_stuck(repo, &since9);
        let repair = self.file_repair(guard, repo, dir, &since9, &jobs);
        RedRepo {
            since: since9,
            jobs,
            repair,
        }
    }

    /// One `main_red_stuck` line when a red outlasts [`STUCK_SECS`]. The time
    /// the red was first seen is kept in the `main_red_at` marker.
    fn note_stuck(&self, repo: &str, since9: &str) {
        if self.dry_run {
            return;
        }
        let first_seen = self.marker_of("main_red_at", repo).and_then(|text| {
            let (seen_since, at) = text.split_once(' ')?;
            if seen_since == since9 {
                at.parse::<i64>().ok()
            } else {
                None
            }
        });
        let Some(at) = first_seen else {
            self.set_marker("main_red_at", repo, Some(&format!("{since9} {}", self.now)));
            return;
        };
        if self.now - at < STUCK_SECS
            || self.marker_of("main_red_stuck", repo).as_deref() == Some(since9)
        {
            return;
        }
        self.announce(&format!(
            "{repo}: main red since {since9} for over 6 h; the guard keeps holding"
        ));
        if self.append_guard_event("main_red_stuck", repo, json!({"since": since9})) {
            self.set_marker("main_red_stuck", repo, Some(since9));
        }
    }

    /// A repository that reads green or suspect: a standing red ends, and the
    /// repair marker with it.
    fn on_clear(&self, guard: &Guard<'_>, repo: &str, dir: &Path, suspects: &[String]) {
        if self.marker_of("main_red", repo).is_some() {
            self.announce(&format!("{repo}: main green"));
            if self.append_guard_event("main_green", repo, json!({})) {
                for name in ["main_red", "main_red_at", "main_red_stuck"] {
                    self.set_marker(name, repo, None);
                }
            }
        }
        if !self.dry_run {
            let filed = self
                .guard_dir()
                .join(format!("{}.filed", guard.ci.repo_key(dir)));
            match std::fs::remove_file(&filed) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => eprintln!(
                    "relais: {}: could not remove {}: {error}",
                    self.slug,
                    filed.display()
                ),
                _ => {}
            }
        }
        self.set_marker("main_ci_unread", repo, None);
        let suspect = (!suspects.is_empty()).then(|| suspects.join("; "));
        let line = suspect
            .as_ref()
            .map(|text| format!("{repo}: main suspect: {text}"));
        self.say_once("main_suspect", repo, suspect.as_deref(), line.as_deref());
    }

    /// How many repair runs for this red ended without a `DONE`.
    fn ended_repairs(&self, repo: &str, since9: &str) -> usize {
        let runs_dir = self.own_dir.join("runs");
        let prefix = main_red_prefix(repo, since9);
        self.events
            .events
            .iter()
            .filter(|(key, entry)| {
                key.starts_with(&prefix)
                    && entry.kind == EventKind::MainRed
                    && matches!(outcome_of(entry, &runs_dir), Outcome::Ended)
            })
            .count()
    }

    /// The marker as it stands for this red: a marker of another since, or a
    /// queued one whose event ended without `DONE`, is dropped; one whose
    /// event answered `DONE` becomes `filed` or `reused`. A dry run changes
    /// nothing.
    fn current_marker(&self, path: &Path, since9: &str) -> Option<Filed> {
        let unparsable = if self.dry_run {
            Unparsable::Keep
        } else {
            Unparsable::Remove
        };
        let found = self.read_filed(path, unparsable)?;
        let drop_it = |this: &Self| {
            if !this.dry_run {
                if let Err(error) = std::fs::remove_file(path) {
                    eprintln!(
                        "relais: {}: could not remove {}: {error}",
                        this.slug,
                        path.display()
                    );
                }
            }
        };
        if found.since != since9 {
            drop_it(self);
            return None;
        }
        if found.state != "queued" {
            return Some(found);
        }
        let runs_dir = self.own_dir.join("runs");
        match self
            .events
            .events
            .get(&found.reference)
            .map(|entry| outcome_of(entry, &runs_dir))
        {
            Some(Outcome::Ended) => {
                drop_it(self);
                None
            }
            Some(Outcome::Done(answer)) => {
                let settled = Filed {
                    state: if answer.reused { "reused" } else { "filed" },
                    since: since9.to_string(),
                    reference: answer.reference,
                };
                if !self.dry_run {
                    if let Err(error) = greenlift_core::fsutil::write_atomic(path, &settled.line())
                    {
                        eprintln!(
                            "relais: {}: could not write {}: {error}",
                            self.slug,
                            path.display()
                        );
                    }
                }
                Some(settled)
            }
            Some(Outcome::Running) => Some(found),
            None if self.marker_is_stale(path) => {
                if !self.dry_run {
                    self.announce(&format!(
                        "dropped {}: its queued repair event is not in the store",
                        path.display()
                    ));
                }
                drop_it(self);
                None
            }
            None => Some(found),
        }
    }

    /// Whether the marker file was written more than [`STALE_QUEUED_SECS`]
    /// before this pass: a queued event that never reached the store by then
    /// is lost, and its marker would hold the red unclaimed for good.
    fn marker_is_stale(&self, path: &Path) -> bool {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.duration_since(SystemTime::UNIX_EPOCH).ok())
            .is_some_and(|written| {
                i64::try_from(written.as_secs()).is_ok_and(|at| self.now - at > STALE_QUEUED_SECS)
            })
    }

    /// One repair per red: reuse what exists, else claim the repo marker and
    /// queue one `main_red` event. Returns the summary's repair word.
    fn file_repair(
        &mut self,
        guard: &Guard<'_>,
        repo: &str,
        dir: &Path,
        since9: &str,
        jobs: &[String],
    ) -> String {
        let path = self
            .guard_dir()
            .join(format!("{}.filed", guard.ci.repo_key(dir)));
        if let Some(found) = self.current_marker(&path, since9) {
            return found.said();
        }
        let existing = guard.ci.existing_repair(dir, since9, jobs);
        if self.dry_run {
            return existing.unwrap_or_else(|| {
                self.report
                    .say(format!("would file repair ticket for {repo}"));
                "would be queued".to_string()
            });
        }
        let key = main_red_key(repo, since9, self.ended_repairs(repo, since9));
        let (claim, queue) = match &existing {
            Some(reference) => (
                Filed {
                    state: "reused",
                    since: since9.to_string(),
                    reference: reference.clone(),
                },
                false,
            ),
            None => (
                Filed {
                    state: "queued",
                    since: since9.to_string(),
                    reference: key.clone(),
                },
                true,
            ),
        };
        match claim_exclusively(&path, &claim.line()) {
            Ok(true) => {
                if queue {
                    self.pending.push(Event {
                        key,
                        kind: EventKind::MainRed,
                        ticket: None,
                        detail: main_red_detail(repo, dir, since9, jobs),
                    });
                }
                claim.said()
            }
            Ok(false) => self
                .read_filed(&path, Unparsable::Keep)
                .map_or_else(|| claim.said(), |won| won.said()),
            Err(error) => {
                self.announce(&format!("could not write {}: {error}", path.display()));
                self.append_guard_event(
                    "main_red_repair_failed",
                    repo,
                    json!({"since": since9, "error": error.to_string()}),
                );
                format!("not filed ({error})")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::programme::drive::{
        next_waits, PassBudget, PassDisk, Ran, Relais, Report, WaitLift,
    };
    use greenlift_programme::programme::drive::Store;
    use greenlift_programme::programme::model::MapStatus;
    use std::cell::{Cell, RefCell};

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
        repair_asks: Cell<usize>,
    }

    impl FakeCi {
        fn new(alpha: Verdict) -> Self {
            Self {
                verdicts: RefCell::new(BTreeMap::from([("alpha".to_string(), alpha)])),
                repair: RefCell::new(None),
                reads: RefCell::new(Vec::new()),
                repair_asks: Cell::new(0),
            }
        }

        fn set(&self, repo: &str, verdict: Verdict) {
            self.verdicts.borrow_mut().insert(repo.to_string(), verdict);
        }
    }

    impl MainCi for FakeCi {
        fn verdict(&self, repo_dir: &Path, writes: CacheWrites) -> Verdict {
            let name = repo_dir.file_name().unwrap().to_string_lossy().into_owned();
            self.reads.borrow_mut().push((name.clone(), writes));
            self.verdicts
                .borrow()
                .get(&name)
                .cloned()
                .unwrap_or(Verdict::Green)
        }

        fn existing_repair(&self, _: &Path, _: &str, _: &[String]) -> Option<String> {
            self.repair_asks.set(self.repair_asks.get() + 1);
            self.repair.borrow().clone()
        }
    }

    /// Answers capacity, and records every command.
    struct FakeRelais(RefCell<Vec<String>>);

    impl Relais for FakeRelais {
        fn run(&self, args: &[String]) -> std::io::Result<Ran> {
            let name = args.get(1).cloned().unwrap_or_default();
            let stdout = if name == "capacity" {
                r#"{"free":5}"#.to_string()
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
                (name == "RELAIS_MAIN_RED_GUARD")
                    .then(|| env_value.map(str::to_string))
                    .flatten()
            };
            let relais = FakeRelais(RefCell::new(Vec::new()));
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
            let mut pass = Pass {
                gate: &gate,
                repo: "alpha".to_string(),
                slug: "p",
                dry_run,
                relais: &relais,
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
                closed: BTreeSet::new(),
                status: Some(MapStatus::Approved),
                anchored: false,
                running: BTreeSet::new(),
                evented: BTreeSet::new(),
                listed: BTreeSet::new(),
                parked: Vec::new(),
                pending: Vec::new(),
                ready: ready.iter().map(|id| id.to_string()).collect(),
                unlaunched: BTreeSet::new(),
                over: Vec::new(),
                done: BTreeSet::new(),
                launched: 0,
                disk_low: None,
                disk: PassDisk::default(),
                ended: Vec::new(),
                budget: PassBudget::default(),
                main_red: Some(guard),
                report: &mut report,
            };
            pass.guard_main_red();
            pass.start_ready().expect("the pass starts");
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
                launch_calls: relais.0.borrow().clone(),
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
    fn the_guard_off_reads_nothing_and_launches_onto_red() {
        let mut harness = Harness::new("mr-off", red(&[JOB]));
        harness.env = Some("off");
        let done = harness.pass(&["t1", "t2"], false, 0);
        harness.pass(&["t1", "t2"], false, 1);
        assert_eq!(done.ready, ["t1", "t2"]);
        assert!(harness.ci.reads.borrow().is_empty());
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

    /// Whether the harness sets `RELAIS_MAIN_RED_GUARD`.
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
                (name == "RELAIS_MAIN_RED_GUARD")
                    .then(|| env_value.map(str::to_string))
                    .flatten()
            };
            let relais = FakeRelais(RefCell::new(Vec::new()));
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
                relais: &relais,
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
                closed: BTreeSet::new(),
                status: Some(MapStatus::Approved),
                anchored: false,
                running: BTreeSet::new(),
                evented: BTreeSet::new(),
                listed: BTreeSet::new(),
                parked: Vec::new(),
                pending: Vec::new(),
                ready: Vec::new(),
                unlaunched: BTreeSet::new(),
                over: Vec::new(),
                done: BTreeSet::new(),
                launched: 0,
                disk_low: None,
                disk: PassDisk::default(),
                ended: Vec::new(),
                budget: PassBudget::default(),
                main_red: Some(guard),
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
