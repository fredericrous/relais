//! Disk reclaim (t48): under the free-space floor the tick frees regenerable
//! space until free space reaches the target (floor + `CLEAR_MARGIN`).
//!
//! The engine is pure over a [`Host`]: it walks the sources in allowlist
//! order, re-reads free space after every step and stops at the target. A
//! directory whose guard path holds a process (`busy`), or a probe that cannot
//! answer (`unknown`), keeps its target. Every removal writes an intent line
//! and then a done line to `reclaimed.jsonl`. Tool cleaners are each tool's
//! own command, never an `rm` of its directory.
//!
//! The never list: `~/Library/Caches` wholesale, Docker/OrbStack, Xcode
//! simulators, git object stores, untracked files of a worktree that are not
//! build output. None of these is a source.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use super::reap::{Out, Runner};
use super::Effects;
use greenlift_core::disk::{volumes, DiskProbe};

/// Where regenerable space comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `target/` of linked worktrees whose owner is gone.
    WorktreeTarget,
    /// Each tool's own cache cleaner.
    ToolCache,
    /// Aged entries of the temp directories.
    Tmp,
}

impl Source {
    /// In the order of their measured yield on this machine.
    pub const ALL: [Source; 3] = [Source::WorktreeTarget, Source::ToolCache, Source::Tmp];

    pub fn word(self) -> &'static str {
        match self {
            Source::WorktreeTarget => "worktree-target",
            Source::ToolCache => "tool-cache",
            Source::Tmp => "tmp",
        }
    }
}

/// A tmp entry smaller than this frees nothing worth a walk and a removal.
pub const TMP_MIN_BYTES: u64 = 64 * 1024 * 1024;
/// A tmp entry younger than this (newest mtime anywhere inside) is kept.
pub const TMP_MIN_AGE_DAYS: u32 = 3;
/// A `target/` with a file modified within this many minutes is kept.
pub const TARGET_IDLE_MINUTES: u32 = 60;

const PROBE_WALL: Duration = Duration::from_secs(30);
/// `greenbelay board` reads every session of a repository: about 30 s on a busy one.
const BOARD_WALL: Duration = Duration::from_secs(120);
/// Tmp entries examined per pass, oldest first.
const TMP_EXAMINED: usize = 60;
const DU_WALL: Duration = Duration::from_secs(120);
const CLEANER_WALL: Duration = Duration::from_secs(300);

/// What one step does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Remove a directory tree or a regular file.
    Remove(PathBuf),
    /// Run a tool's own cleaner.
    Command(Vec<String>),
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Action::Remove(path) => path.display().to_string(),
            Action::Command(argv) => argv.join(" "),
        }
    }
}

/// One thing a source offers to free.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub source: Source,
    pub action: Action,
    /// The path whose holders (a cwd, an open file) keep the step.
    pub guard: Option<PathBuf>,
    /// Expected bytes; 0 when unknown.
    pub estimate: u64,
}

/// What one source offers: steps to run, and candidates kept unlisted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// A candidate a probe could not clear: reported `kept:unknown`.
    pub kept: Vec<Entry>,
}

impl Plan {
    fn unknown(&mut self, source: Source, label: String, why: String) {
        self.kept.push(Entry {
            source,
            label,
            estimate: 0,
            outcome: Outcome::Unknown(why),
        });
    }
}

/// What the engine needs from the machine.
pub trait Host {
    /// Free bytes on the tightest watched volume.
    fn free(&self) -> Option<u64>;
    /// The steps of one source, and the candidates it kept for a reason;
    /// `Err` when the source cannot be listed at all. `stop` turns true
    /// when the pass is over (interrupt or budget): listing ends early.
    fn plan(&self, source: Source, stop: &dyn Fn() -> bool) -> Result<Plan, String>;
    /// A pid holding `path` (a cwd or an open file), none, or why not known.
    fn holder(&self, path: &Path) -> Result<Option<u32>, String>;
    /// Does the step.
    fn execute(&self, action: &Action) -> Result<(), String>;
}

/// How a step ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Removed(u64),
    WouldFree,
    Busy(u32),
    Unknown(String),
    Failed(String),
}

impl Outcome {
    /// Bytes this outcome freed.
    pub fn freed_bytes(&self) -> u64 {
        match self {
            Outcome::Removed(bytes) => *bytes,
            Outcome::WouldFree | Outcome::Busy(_) | Outcome::Unknown(_) | Outcome::Failed(_) => 0,
        }
    }

    /// Why a step was kept or failed, for a person or a program.
    pub fn reason(&self) -> Option<String> {
        match self {
            Outcome::Busy(pid) => Some(format!("pid {pid} holds it")),
            Outcome::Unknown(why) | Outcome::Failed(why) => Some(why.clone()),
            Outcome::Removed(_) | Outcome::WouldFree => None,
        }
    }

    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Removed(_) => "removed",
            Outcome::WouldFree => "would free",
            Outcome::Busy(_) => "kept:busy",
            Outcome::Unknown(_) => "kept:unknown",
            Outcome::Failed(_) => "failed",
        }
    }
}

/// One line of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub source: Source,
    pub label: String,
    pub estimate: u64,
    pub outcome: Outcome,
}

impl Entry {
    pub fn line(&self) -> String {
        let bytes = match &self.outcome {
            Outcome::Removed(freed) => *freed,
            Outcome::WouldFree | Outcome::Busy(_) | Outcome::Unknown(_) | Outcome::Failed(_) => {
                self.estimate
            }
        };
        let why = match &self.outcome {
            Outcome::Busy(pid) => format!(" (pid {pid})"),
            Outcome::Unknown(why) | Outcome::Failed(why) => format!(" ({why})"),
            Outcome::Removed(_) | Outcome::WouldFree => String::new(),
        };
        format!(
            "{} {} {} {}{why}",
            self.source.word(),
            self.label,
            super::disk_floor::human(bytes),
            self.outcome.word()
        )
    }
}

/// The result of one pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub entries: Vec<Entry>,
    pub free_before: Option<u64>,
    pub free_after: Option<u64>,
    pub target: u64,
    pub reached: bool,
    /// A source that could not be listed or a free reading that failed.
    pub notes: Vec<String>,
}

impl Report {
    pub fn freed(&self) -> u64 {
        self.entries
            .iter()
            .map(|entry| entry.outcome.freed_bytes())
            .sum()
    }

    pub fn removed(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| matches!(entry.outcome, Outcome::Removed(_)))
            .count()
    }

    /// True when a step failed or a probe could not answer.
    pub fn troubled(&self) -> bool {
        !self.notes.is_empty()
            || self
                .entries
                .iter()
                .any(|entry| matches!(entry.outcome, Outcome::Failed(_) | Outcome::Unknown(_)))
    }

    /// Exit 0 means the target is reached or nothing was needed.
    pub fn ok(&self) -> bool {
        self.reached && !self.troubled()
    }

    pub fn json(&self) -> serde_json::Value {
        let steps: Vec<_> = self
            .entries
            .iter()
            .map(|entry| {
                json!({
                    "source": entry.source.word(),
                    "target": entry.label,
                    "estimate_bytes": entry.estimate,
                    "outcome": entry.outcome.word(),
                    "reason": entry.outcome.reason(),
                    "freed_bytes": entry.outcome.freed_bytes(),
                })
            })
            .collect();
        json!({
            "steps": steps,
            "removed": self.removed(),
            "freed_bytes": self.freed(),
            "free_bytes": self.free_after,
            "target_bytes": self.target,
            "reached_target": self.reached,
            "notes": self.notes,
        })
    }

    pub fn lines(&self, effects: Effects) -> Vec<String> {
        use super::disk_floor::human;
        let mode = if effects == Effects::DryRun {
            "dry run"
        } else {
            "reclaiming"
        };
        let free = self.free_before.map_or("unknown".into(), human);
        let mut out = vec![format!(
            "reclaim ({mode}): free {free}, target {}",
            human(self.target)
        )];
        if let Some(before) = self.free_before {
            if before >= self.target && self.entries.is_empty() {
                out.push(format!(
                    "free {} >= target {}, nothing to do",
                    human(before),
                    human(self.target)
                ));
                return out;
            }
        }
        out.extend(self.entries.iter().map(Entry::line));
        out.extend(self.notes.iter().map(|note| format!("note: {note}")));
        let now = self.free_after.map_or("unknown".into(), human);
        let verb = if effects == Effects::DryRun {
            "would free"
        } else {
            "freed"
        };
        let amount = if effects == Effects::DryRun {
            self.entries
                .iter()
                .filter(|entry| entry.outcome == Outcome::WouldFree)
                .map(|entry| entry.estimate)
                .sum()
        } else {
            self.freed()
        };
        out.push(format!(
            "{verb} {}, free now {now}{}",
            human(amount),
            if self.reached {
                String::new()
            } else {
                format!(
                    "; still below target: free {now}, need {}; {} kept, free space by hand or lower RELAIS_DISK_FLOOR_GIB",
                    human(self.target),
                    self.entries
                        .iter()
                        .filter(|entry| {
                            matches!(
                                entry.outcome,
                                Outcome::Busy(_) | Outcome::Unknown(_) | Outcome::Failed(_)
                            )
                        })
                        .count()
                )
            }
        ));
        out
    }
}

/// Where the ledger lives.
pub fn ledger_path(state_dir: &Path) -> PathBuf {
    super::orchestrator::dir(state_dir).join("reclaimed.jsonl")
}

fn append(file: &Path, record: &serde_json::Value) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut handle = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    handle.write_all(format!("{record}\n").as_bytes())
}

/// How one executed step ended, and a ledger trouble to report.
struct Executed {
    outcome: Outcome,
    ledger_note: Option<String>,
}

/// Runs one step: intent line, the action, done line.
fn execute(host: &dyn Host, step: &Step, ledger: &Path) -> Executed {
    let label = step.action.label();
    let before = host.free();
    let intent = json!({
        "at": super::orchestrator::now_rfc3339(),
        "phase": "intent",
        "source": step.source.word(),
        "target": label,
        "estimate_bytes": step.estimate,
    });
    if let Err(error) = append(ledger, &intent) {
        return Executed {
            outcome: Outcome::Failed(format!("ledger: {error}")),
            ledger_note: None,
        };
    }
    let outcome_line = |phase: &str, freed: Option<u64>, why: Option<&str>| {
        json!({
            "at": super::orchestrator::now_rfc3339(),
            "phase": phase,
            "source": step.source.word(),
            "target": label,
            "freed_bytes": freed,
            "estimate_bytes": step.estimate,
            "error": why,
        })
    };
    if let Err(why) = host.execute(&step.action) {
        let ledger_note = append(ledger, &outcome_line("failed", None, Some(&why)))
            .err()
            .map(|error| format!("ledger: {error}"));
        return Executed {
            outcome: Outcome::Failed(why),
            ledger_note,
        };
    }
    // A reading that failed before or after leaves the freed figure unknown:
    // never the whole free space.
    let freed = match (before, host.free()) {
        (Some(before), Some(after)) => after.saturating_sub(before),
        (None, _) | (_, None) => 0,
    };
    let ledger_note = append(ledger, &outcome_line("done", Some(freed), None))
        .err()
        .map(|error| format!("ledger: {error}"));
    Executed {
        outcome: Outcome::Removed(freed),
        ledger_note,
    }
}

/// One pass. `ledger` is where the real steps are written (ignored in a dry
/// run); `stop` ends the pass between two steps and inside a listing.
pub fn reclaim(
    host: &dyn Host,
    target: u64,
    effects: Effects,
    ledger: &Path,
    stop: &dyn Fn() -> bool,
) -> Report {
    let mut report = Report {
        target,
        free_before: host.free(),
        ..Report::default()
    };
    let Some(start) = report.free_before else {
        report.notes.push("free space could not be read".into());
        return report;
    };
    report.free_after = Some(start);
    if start >= target {
        report.reached = true;
        return report;
    }
    // In a dry run nothing is freed: the estimates stand in for the reading.
    let mut simulated = 0u64;
    let mut last_good = start;
    'sources: for source in Source::ALL {
        let plan = match host.plan(source, stop) {
            Ok(plan) => plan,
            Err(why) => {
                report.notes.push(format!("{}: {why}", source.word()));
                continue;
            }
        };
        report.entries.extend(plan.kept);
        if stop() {
            report.notes.push("interrupted or out of time".into());
            break 'sources;
        }
        for step in plan.steps {
            if stop() {
                report.notes.push("interrupted or out of time".into());
                break 'sources;
            }
            let current = if effects == Effects::DryRun {
                start.saturating_add(simulated)
            } else {
                last_good = host.free().unwrap_or(last_good);
                last_good
            };
            if current >= target {
                break 'sources;
            }
            let mut entry = Entry {
                source: step.source,
                label: step.action.label(),
                estimate: step.estimate,
                outcome: Outcome::WouldFree,
            };
            let held = match &step.guard {
                Some(guard) => host.holder(guard),
                None => Ok(None),
            };
            match (held, effects) {
                (Ok(Some(pid)), _) => entry.outcome = Outcome::Busy(pid),
                (Err(why), _) => entry.outcome = Outcome::Unknown(why),
                (Ok(None), Effects::DryRun) => {
                    simulated = simulated.saturating_add(step.estimate);
                }
                (Ok(None), Effects::Write) => {
                    let done = execute(host, &step, ledger);
                    entry.outcome = done.outcome;
                    report.notes.extend(done.ledger_note);
                }
            }
            report.entries.push(entry);
        }
    }
    let end = match effects {
        Effects::DryRun => start.saturating_add(simulated),
        Effects::Write => host.free().unwrap_or(last_good),
    };
    report.free_after = Some(end);
    report.reached = end >= target;
    report
}

/// The machine: `lsof`, `find`, `du`, `greenbelay board` and the tools.
pub struct RealHost<'a> {
    pub probe: &'a dyn DiskProbe,
    /// Paths whose volumes are watched.
    pub watched: Vec<PathBuf>,
    /// Repositories whose worktrees are candidates.
    pub repos: Vec<PathBuf>,
    pub tmp_roots: Vec<PathBuf>,
    /// The smallest temp entry worth removing: [`TMP_MIN_BYTES`].
    pub tmp_min_bytes: u64,
    pub home: PathBuf,
    pub runner: &'a dyn Runner,
    /// Process cwds, from one `lsof` at construction.
    pub cwds: Result<Vec<(u32, PathBuf)>, String>,
}

impl<'a> RealHost<'a> {
    pub fn new(
        probe: &'a dyn DiskProbe,
        watched: Vec<PathBuf>,
        repos: Vec<PathBuf>,
        home: PathBuf,
        runner: &'a dyn Runner,
    ) -> Self {
        let mut tmp_roots = vec![PathBuf::from("/private/tmp")];
        if let Some(tmpdir) = std::env::var_os("TMPDIR").filter(|v| !v.is_empty()) {
            tmp_roots.push(PathBuf::from(tmpdir));
        }
        let cwds = super::reap::busy_pids(runner, &home);
        Self {
            probe,
            watched,
            repos,
            tmp_roots,
            tmp_min_bytes: TMP_MIN_BYTES,
            home,
            runner,
            cwds,
        }
    }

    fn run(&self, program: &str, args: &[&str], wall: Duration) -> Result<Out, String> {
        self.runner.run(program, args, &self.home, wall)
    }

    /// `du -sk`, in bytes; `None` when it cannot say.
    fn size(&self, path: &Path) -> Option<u64> {
        let text = path.to_string_lossy();
        let out = self.run("du", &["-sk", &text], DU_WALL).ok()?;
        if out.code != 0 {
            return None;
        }
        let kib = out.stdout.split_whitespace().next()?.parse::<u64>().ok()?;
        Some(kib.saturating_mul(1024))
    }

    /// Whether anything under `path` changed within `find_args` (a `-mtime`
    /// or `-mmin` test): `Err` when the walk could not finish.
    fn recent(&self, path: &Path, find_args: &[&str]) -> Result<bool, String> {
        let text = path.to_string_lossy();
        let mut args = vec![&*text];
        args.extend_from_slice(find_args);
        args.extend_from_slice(&["-print", "-quit"]);
        let out = self
            .run("find", &args, PROBE_WALL)
            .map_err(|cause| format!("find: {cause}"))?;
        if out.code != 0 && out.stdout.is_empty() {
            return Err(format!("find exit {}", out.code));
        }
        Ok(!out.stdout.trim().is_empty())
    }

    /// The worktrees `git worktree list` knows in `repo`, main first.
    fn worktrees_of(&self, repo: &Path) -> Result<Vec<super::reap::Worktree>, String> {
        let out = self
            .runner
            .run(
                "git",
                &["worktree", "list", "--porcelain"],
                repo,
                PROBE_WALL,
            )
            .map_err(|cause| format!("git worktree list: {cause}"))?;
        if out.code != 0 {
            return Err(format!("git worktree list exit {}", out.code));
        }
        Ok(super::reap::parse_worktrees(&out.stdout))
    }

    fn registered_worktrees(&self) -> Result<Vec<PathBuf>, String> {
        let mut found = Vec::new();
        for repo in &self.repos {
            found.extend(
                self.worktrees_of(repo)?
                    .into_iter()
                    .map(|wt| super::reap::canonical(&wt.path)),
            );
        }
        Ok(found)
    }

    /// The `target/` of a gone worktree of `repo`, as steps; a candidate a
    /// probe cannot clear goes to `plan.kept`.
    fn targets_of(&self, repo: &Path) -> Result<Plan, String> {
        let mut plan = Plan::default();
        // The board is slow: ask it only for a repository that has a linked
        // worktree holding a build directory.
        let has_build = self
            .worktrees_of(repo)?
            .iter()
            .skip(1)
            .any(|wt| wt.path.join("target").is_dir() && wt.path.join("Cargo.toml").is_file());
        if !has_build {
            return Ok(plan);
        }
        let out = self
            .runner
            .run("greenbelay", &["board", "--json"], repo, BOARD_WALL)
            .map_err(|cause| format!("greenbelay board: {cause}"))?;
        if out.code != 0 {
            return Err(format!("greenbelay board exit {}", out.code));
        }
        for worktree in gone_worktrees(&out.stdout, repo)? {
            let target = worktree.join("target");
            let plain = std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_dir());
            if !plain || !worktree.join("Cargo.toml").is_file() {
                continue;
            }
            match self.recent(&target, &["-mmin", &format!("-{TARGET_IDLE_MINUTES}")]) {
                Ok(false) => plan.steps.push(Step {
                    source: Source::WorktreeTarget,
                    estimate: self.size(&target).unwrap_or(0),
                    action: Action::Remove(target),
                    guard: Some(worktree),
                }),
                Ok(true) => {}
                Err(why) => plan.unknown(Source::WorktreeTarget, target.display().to_string(), why),
            }
        }
        Ok(plan)
    }

    fn worktree_targets(&self, stop: &dyn Fn() -> bool) -> Plan {
        let mut plan = Plan::default();
        for repo in &self.repos {
            if stop() {
                break;
            }
            // One repository's failure keeps its candidates, not the others'.
            match self.targets_of(repo) {
                Ok(found) => {
                    plan.steps.extend(found.steps);
                    plan.kept.extend(found.kept);
                }
                Err(why) => {
                    plan.unknown(Source::WorktreeTarget, repo.display().to_string(), why);
                }
            }
        }
        plan.steps.sort_by(|a, b| b.estimate.cmp(&a.estimate));
        plan
    }

    /// Whether `path` holds a `.git` within four levels; `Err` when the
    /// probe could not answer.
    fn holds_git(&self, path: &Path) -> Result<bool, String> {
        let text = path.to_string_lossy();
        let args = [&*text, "-maxdepth", "4", "-name", ".git", "-print", "-quit"];
        let out = self
            .run("find", &args, PROBE_WALL)
            .map_err(|cause| format!("find: {cause}"))?;
        if out.code != 0 {
            return Err(format!("find exit {}", out.code));
        }
        Ok(!out.stdout.trim().is_empty())
    }

    /// The aged candidates of the temp roots that pass the cheap checks,
    /// oldest first.
    fn tmp_candidates(&self, mine: u32, worktrees: &[PathBuf]) -> Vec<PathBuf> {
        let mut seen = std::collections::BTreeSet::new();
        let mut cheap: Vec<(Option<std::time::SystemTime>, PathBuf)> = Vec::new();
        let min_age = Duration::from_secs(u64::from(TMP_MIN_AGE_DAYS) * 86_400);
        for root in &self.tmp_roots {
            let root = super::reap::canonical(root);
            if !seen.insert(root.clone()) {
                continue;
            }
            let Ok(read) = std::fs::read_dir(&root) else {
                continue;
            };
            for entry in read.flatten() {
                let path = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                let aged = meta
                    .modified()
                    .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > min_age));
                let overlaps_worktree = worktrees
                    .iter()
                    .any(|wt| wt.starts_with(&path) || path.starts_with(wt));
                if tmp_name_ok(&entry.file_name().to_string_lossy())
                    && (meta.is_dir() || meta.is_file())
                    && file_owner(&meta) == Some(mine)
                    && aged
                    && !overlaps_worktree
                {
                    cheap.push((meta.modified().ok(), path));
                }
            }
        }
        // Oldest first, a bounded number: each needs a walk.
        cheap.sort();
        cheap
            .into_iter()
            .take(TMP_EXAMINED)
            .map(|(_, path)| path)
            .collect()
    }

    fn tmp_entries(&self, stop: &dyn Fn() -> bool) -> Result<Plan, String> {
        let home = std::fs::metadata(&self.home)
            .map_err(|cause| format!("{}: {cause}", self.home.display()))?;
        // Without a file owner (off unix) nothing in the temp roots is provably
        // the person's own, so nothing is reclaimed from them.
        let Some(mine) = file_owner(&home) else {
            return Ok(Plan::default());
        };
        let worktrees = self.registered_worktrees()?;
        let mut plan = Plan::default();
        for path in self.tmp_candidates(mine, &worktrees) {
            if stop() {
                break;
            }
            let label = path.display().to_string();
            match self.holds_git(&path) {
                Ok(false) => {}
                Ok(true) => continue,
                Err(why) => {
                    plan.unknown(Source::Tmp, label, why);
                    continue;
                }
            }
            match self.recent(&path, &["-mtime", &format!("-{TMP_MIN_AGE_DAYS}")]) {
                Ok(false) => {}
                Ok(true) => continue,
                Err(why) => {
                    plan.unknown(Source::Tmp, label, why);
                    continue;
                }
            }
            match self.size(&path) {
                Some(estimate) if estimate >= self.tmp_min_bytes => plan.steps.push(Step {
                    source: Source::Tmp,
                    estimate,
                    guard: Some(path.clone()),
                    action: Action::Remove(path),
                }),
                Some(_) => {}
                None => plan.unknown(Source::Tmp, label, "du could not size it".into()),
            }
        }
        plan.steps.sort_by(|a, b| b.estimate.cmp(&a.estimate));
        Ok(plan)
    }

    /// Whether a process named `tool` runs: a cleaner never meets its own
    /// tool mid-run. `None` when `pgrep` could not answer.
    fn tool_running(&self, tool: &str) -> Option<bool> {
        let out = self.run("pgrep", &["-x", tool], PROBE_WALL).ok()?;
        match out.code {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }

    fn tool_caches(&self) -> Plan {
        let in_home = |rel: &str| self.home.join(rel);
        let tools: [(&str, &[&str], PathBuf); 6] = [
            (
                "cargo-cache",
                &["cargo", "cache", "--autoclean"],
                in_home(".cargo/registry"),
            ),
            (
                "npm",
                &["npm", "cache", "clean", "--force"],
                in_home(".npm"),
            ),
            (
                "go",
                &["go", "clean", "-cache"],
                in_home("Library/Caches/go-build"),
            ),
            ("uv", &["uv", "cache", "prune"], in_home(".cache/uv")),
            (
                "brew",
                &["brew", "cleanup", "-s"],
                in_home("Library/Caches/Homebrew"),
            ),
            (
                "pnpm",
                &["pnpm", "store", "prune"],
                in_home(".local/share/pnpm/store"),
            ),
        ];
        let mut plan = Plan::default();
        for (binary, argv, dir) in tools {
            if !on_path(binary) {
                continue;
            }
            let tool = argv[0];
            let action = Action::Command(argv.iter().map(ToString::to_string).collect());
            match self.tool_running(tool) {
                Some(false) => plan.steps.push(Step {
                    source: Source::ToolCache,
                    estimate: self.size(&dir).unwrap_or(0),
                    action,
                    guard: None,
                }),
                Some(true) => plan.kept.push(Entry {
                    source: Source::ToolCache,
                    label: action.label(),
                    estimate: 0,
                    outcome: Outcome::Unknown(format!("{tool} is running")),
                }),
                None => plan.unknown(Source::ToolCache, action.label(), "pgrep failed".into()),
            }
        }
        plan.steps.sort_by(|a, b| b.estimate.cmp(&a.estimate));
        plan
    }
}

impl Host for RealHost<'_> {
    fn free(&self) -> Option<u64> {
        volumes(self.probe, &self.watched)
            .into_iter()
            .map(|volume| volume.available)
            .min()
    }

    fn plan(&self, source: Source, stop: &dyn Fn() -> bool) -> Result<Plan, String> {
        match source {
            Source::WorktreeTarget => Ok(self.worktree_targets(stop)),
            Source::Tmp => self.tmp_entries(stop),
            Source::ToolCache => Ok(self.tool_caches()),
        }
    }

    fn holder(&self, path: &Path) -> Result<Option<u32>, String> {
        let table = self.cwds.as_ref().map_err(Clone::clone)?;
        if let Some(pid) = super::reap::inside(table, path) {
            return Ok(Some(pid));
        }
        // An open file under it: `lsof -t +D` for a directory, `lsof -t` for
        // a file; one pid per holder, exit 1 and no output for none.
        let text = path.to_string_lossy();
        let args: Vec<&str> = if path.is_dir() {
            vec!["-t", "+D", &text]
        } else {
            vec!["-t", &text]
        };
        let out = self
            .run("lsof", &args, PROBE_WALL)
            .map_err(|cause| format!("lsof: {cause}"))?;
        let first = out
            .stdout
            .lines()
            .next()
            .and_then(|line| line.trim().parse::<u32>().ok());
        match (first, out.code) {
            (Some(pid), _) => Ok(Some(pid)),
            (None, 1) if out.stderr.trim().is_empty() => Ok(None),
            (None, code) => Err(format!("lsof exit {code}")),
        }
    }

    fn execute(&self, action: &Action) -> Result<(), String> {
        match action {
            Action::Remove(path) => {
                // Re-checked at the moment of removal: a link swapped in
                // since the listing is never followed.
                let meta = std::fs::symlink_metadata(path)
                    .map_err(|cause| format!("{}: {cause}", path.display()))?;
                if meta.file_type().is_symlink() {
                    return Err("now a symlink".into());
                }
                let removed = if meta.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                };
                removed.map_err(|cause| format!("{}: {cause}", path.display()))
            }
            Action::Command(argv) => {
                let Some((program, rest)) = argv.split_first() else {
                    return Err("empty command".into());
                };
                let args: Vec<&str> = rest.iter().map(String::as_str).collect();
                let out = self.run(program, &args, CLEANER_WALL)?;
                if out.code == 0 {
                    Ok(())
                } else {
                    Err(format!("exit {}", out.code))
                }
            }
        }
    }
}

/// The owner of a file, where the platform has one.
#[cfg(unix)]
fn file_owner(meta: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.uid())
}

/// Off unix a file has no owner to read.
#[cfg(not(unix))]
fn file_owner(_meta: &std::fs::Metadata) -> Option<u32> {
    None
}

/// A tmp entry name the reclaim may consider.
pub fn tmp_name_ok(name: &str) -> bool {
    !(name.starts_with('.') || name.starts_with("claude-") || name.starts_with("com.apple."))
}

fn on_path(binary: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(binary).is_file()))
}

/// The linked worktrees of `repo` whose owner reads `gone` in the output of
/// `greenbelay board --json`. A document of another shape is an error: a
/// renamed key must not read as "nothing to free".
pub fn gone_worktrees(board: &str, repo: &Path) -> Result<Vec<PathBuf>, String> {
    let document: serde_json::Value =
        serde_json::from_str(board).map_err(|cause| format!("board json: {cause}"))?;
    let here = super::reap::canonical(repo);
    let boards = match &document {
        serde_json::Value::Array(rows) => rows.as_slice(),
        other => std::slice::from_ref(other),
    };
    let ours = boards.iter().find(|entry| {
        entry
            .get("path")
            .and_then(|path| path.as_str())
            .is_some_and(|path| super::reap::canonical(Path::new(path)) == here)
    });
    let Some(worktrees) = ours
        .and_then(|entry| entry.get("worktrees"))
        .and_then(|list| list.as_array())
    else {
        return Err("board json: no worktrees for this repository".into());
    };
    let mut found = Vec::new();
    for worktree in worktrees {
        let Some(path) = worktree.get("path").and_then(|path| path.as_str()) else {
            continue;
        };
        let gone = worktree
            .get("owner")
            .and_then(|owner| owner.get("state"))
            .and_then(|state| state.as_str())
            == Some("gone");
        let path = PathBuf::from(path);
        if gone && super::reap::canonical(&path) != here {
            found.push(path);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests;
