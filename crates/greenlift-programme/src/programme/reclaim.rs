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

/// The sources, in the order of their expected yield on this machine.
pub const SOURCES: [&str; 3] = ["worktree-target", "tool-cache", "tmp"];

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
    pub source: &'static str,
    pub action: Action,
    /// The path whose holders (a cwd, an open file) keep the step.
    pub guard: Option<PathBuf>,
    /// Expected bytes; 0 when unknown.
    pub estimate: u64,
}

/// What the engine needs from the machine.
pub trait Host {
    /// Free bytes on the tightest watched volume.
    fn free(&self) -> Option<u64>;
    /// The steps of one source; `Err` when the source cannot be listed.
    fn plan(&self, source: &str) -> Result<Vec<Step>, String>;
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
    pub source: &'static str,
    pub label: String,
    pub estimate: u64,
    pub outcome: Outcome,
}

impl Entry {
    pub fn line(&self) -> String {
        let bytes = match &self.outcome {
            Outcome::Removed(freed) => *freed,
            _ => self.estimate,
        };
        let why = match &self.outcome {
            Outcome::Busy(pid) => format!(" (pid {pid})"),
            Outcome::Unknown(why) | Outcome::Failed(why) => format!(" ({why})"),
            _ => String::new(),
        };
        format!(
            "{} {} {} {}{why}",
            self.source,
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
            .map(|entry| match entry.outcome {
                Outcome::Removed(bytes) => bytes,
                _ => 0,
            })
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
                    "source": entry.source,
                    "target": entry.label,
                    "estimate_bytes": entry.estimate,
                    "outcome": entry.outcome.word(),
                    "freed_bytes": match entry.outcome { Outcome::Removed(b) => b, _ => 0 },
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
                    "; still below target: free {now}, need {}; try 'relais programme reclaim --dry-run'",
                    human(self.target)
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

/// Runs one step: intent line, the action, done line.
fn execute(host: &dyn Host, step: &Step, ledger: &Path, notes: &mut Vec<String>) -> Outcome {
    let label = step.action.label();
    let before = host.free().unwrap_or(0);
    let intent = json!({
        "at": super::orchestrator::now_rfc3339(),
        "phase": "intent",
        "source": step.source,
        "target": label,
        "estimate_bytes": step.estimate,
    });
    if let Err(error) = append(ledger, &intent) {
        return Outcome::Failed(format!("ledger: {error}"));
    }
    if let Err(why) = host.execute(&step.action) {
        return Outcome::Failed(why);
    }
    let freed = host.free().unwrap_or(before).saturating_sub(before);
    let done = json!({
        "at": super::orchestrator::now_rfc3339(),
        "phase": "done",
        "source": step.source,
        "target": label,
        "freed_bytes": freed,
        "estimate_bytes": step.estimate,
    });
    if let Err(error) = append(ledger, &done) {
        notes.push(format!("ledger: {error}"));
    }
    Outcome::Removed(freed)
}

/// One pass. `ledger` is where the real steps are written (ignored in a dry
/// run); `interrupted` ends the pass between two steps.
pub fn reclaim(
    host: &dyn Host,
    target: u64,
    effects: Effects,
    ledger: &Path,
    interrupted: &dyn Fn() -> bool,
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
    // In a dry run nothing is freed: the estimates stand in for the reading.
    let mut simulated = 0u64;
    let now = |simulated: u64| host.free().unwrap_or(start).saturating_add(simulated);
    report.free_after = Some(start);
    if start >= target {
        report.reached = true;
        return report;
    }
    'sources: for source in SOURCES {
        let steps = match host.plan(source) {
            Ok(steps) => steps,
            Err(why) => {
                report.notes.push(format!("{source}: {why}"));
                continue;
            }
        };
        for step in steps {
            if interrupted() {
                report.notes.push("interrupted".into());
                break 'sources;
            }
            let current = if effects == Effects::DryRun {
                start.saturating_add(simulated)
            } else {
                now(0)
            };
            if current >= target {
                break 'sources;
            }
            let label = step.action.label();
            let mut entry = Entry {
                source: step.source,
                label: label.clone(),
                estimate: step.estimate,
                outcome: Outcome::WouldFree,
            };
            let held = match &step.guard {
                Some(guard) => host.holder(guard),
                None => Ok(None),
            };
            match held {
                Ok(Some(pid)) => entry.outcome = Outcome::Busy(pid),
                Err(why) => entry.outcome = Outcome::Unknown(why),
                Ok(None) if effects == Effects::DryRun => {
                    simulated = simulated.saturating_add(step.estimate);
                }
                Ok(None) => entry.outcome = execute(host, &step, ledger, &mut report.notes),
            }
            report.entries.push(entry);
        }
    }
    let end = if effects == Effects::DryRun {
        start.saturating_add(simulated)
    } else {
        host.free().unwrap_or(start)
    };
    report.free_after = Some(end);
    report.reached = end >= target;
    report
}

// ---- the real host ------------------------------------------------------

/// The machine: `lsof`, `find`, `du`, `greenbelay board` and the tools.
pub struct RealHost<'a> {
    pub probe: &'a dyn DiskProbe,
    /// Paths whose volumes are watched.
    pub watched: Vec<PathBuf>,
    /// Repositories whose worktrees are candidates.
    pub repos: Vec<PathBuf>,
    pub tmp_roots: Vec<PathBuf>,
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
            home,
            runner,
            cwds,
        }
    }

    fn run(&self, program: &str, args: &[&str], wall: Duration) -> Result<Out, String> {
        self.runner.run(program, args, &self.home, wall)
    }

    /// `du -sk`, in bytes; 0 when it cannot say.
    fn size(&self, path: &Path) -> u64 {
        let text = path.to_string_lossy();
        match self.run("du", &["-sk", &text], DU_WALL) {
            Ok(out) if out.code == 0 => out
                .stdout
                .split_whitespace()
                .next()
                .and_then(|kib| kib.parse::<u64>().ok())
                .map_or(0, |kib| kib * 1024),
            _ => 0,
        }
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

    fn registered_worktrees(&self) -> Result<Vec<PathBuf>, String> {
        let mut found = Vec::new();
        for repo in &self.repos {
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
            found.extend(
                super::reap::parse_worktrees(&out.stdout)
                    .into_iter()
                    .map(|wt| super::reap::canonical(&wt.path)),
            );
        }
        Ok(found)
    }

    fn worktree_targets(&self) -> Result<Vec<Step>, String> {
        let mut steps = Vec::new();
        for repo in &self.repos {
            // The board is slow: ask it only for a repository that has a
            // linked worktree holding a build directory.
            let listed = self
                .runner
                .run(
                    "git",
                    &["worktree", "list", "--porcelain"],
                    repo,
                    PROBE_WALL,
                )
                .map_err(|cause| format!("git worktree list: {cause}"))?;
            if listed.code != 0 {
                return Err(format!("git worktree list exit {}", listed.code));
            }
            let has_build = super::reap::parse_worktrees(&listed.stdout)
                .iter()
                .skip(1)
                .any(|wt| wt.path.join("target").is_dir() && wt.path.join("Cargo.toml").is_file());
            if !has_build {
                continue;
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
                let plain = std::fs::symlink_metadata(&target)
                    .map(|meta| meta.is_dir())
                    .unwrap_or(false);
                if !plain || !worktree.join("Cargo.toml").is_file() {
                    continue;
                }
                match self.recent(&target, &["-mmin", &format!("-{TARGET_IDLE_MINUTES}")]) {
                    Ok(false) => {}
                    Ok(true) | Err(_) => continue,
                }
                steps.push(Step {
                    source: "worktree-target",
                    estimate: self.size(&target),
                    action: Action::Remove(target),
                    guard: Some(worktree),
                });
            }
        }
        steps.sort_by(|a, b| b.estimate.cmp(&a.estimate));
        Ok(steps)
    }

    fn tmp_entries(&self) -> Result<Vec<Step>, String> {
        use std::os::unix::fs::MetadataExt;
        let mine = std::fs::metadata(&self.home)
            .map_err(|cause| format!("{}: {cause}", self.home.display()))?
            .uid();
        let worktrees = self.registered_worktrees()?;
        let mut seen = std::collections::BTreeSet::new();
        let mut steps = Vec::new();
        let mut cheap: Vec<(Option<std::time::SystemTime>, PathBuf)> = Vec::new();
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
                let aged = meta.modified().is_ok_and(|at| {
                    at.elapsed().is_ok_and(|age| {
                        age > Duration::from_secs(u64::from(TMP_MIN_AGE_DAYS) * 86_400)
                    })
                });
                if !tmp_name_ok(&entry.file_name().to_string_lossy())
                    || !(meta.is_dir() || meta.is_file())
                    || meta.uid() != mine
                    || !aged
                    || worktrees
                        .iter()
                        .any(|wt| wt.starts_with(&path) || path.starts_with(wt))
                {
                    continue;
                }
                cheap.push((meta.modified().ok(), path));
            }
        }
        // Oldest first, a bounded number: each needs a walk.
        cheap.sort();
        for (_, path) in cheap.into_iter().take(TMP_EXAMINED) {
            let has_git = self
                .run(
                    "find",
                    &[
                        &path.to_string_lossy(),
                        "-maxdepth",
                        "4",
                        "-name",
                        ".git",
                        "-print",
                        "-quit",
                    ],
                    PROBE_WALL,
                )
                .map(|out| out.code != 0 || !out.stdout.trim().is_empty())
                .unwrap_or(true);
            if has_git {
                continue;
            }
            match self.recent(&path, &["-mtime", &format!("-{TMP_MIN_AGE_DAYS}")]) {
                Ok(false) => {}
                Ok(true) | Err(_) => continue,
            }
            let estimate = self.size(&path);
            if estimate < TMP_MIN_BYTES {
                continue;
            }
            steps.push(Step {
                source: "tmp",
                estimate,
                guard: Some(path.clone()),
                action: Action::Remove(path),
            });
        }
        steps.sort_by(|a, b| b.estimate.cmp(&a.estimate));
        Ok(steps)
    }

    fn tool_caches(&self) -> Vec<Step> {
        let h = |rel: &str| self.home.join(rel);
        let tools: [(&str, &[&str], PathBuf); 6] = [
            (
                "cargo-cache",
                &["cargo", "cache", "--autoclean"],
                h(".cargo/registry"),
            ),
            ("npm", &["npm", "cache", "clean", "--force"], h(".npm")),
            (
                "go",
                &["go", "clean", "-cache"],
                h("Library/Caches/go-build"),
            ),
            ("uv", &["uv", "cache", "prune"], h(".cache/uv")),
            (
                "brew",
                &["brew", "cleanup", "-s"],
                h("Library/Caches/Homebrew"),
            ),
            (
                "pnpm",
                &["pnpm", "store", "prune"],
                h(".local/share/pnpm/store"),
            ),
        ];
        let mut steps: Vec<Step> = tools
            .into_iter()
            .filter(|(binary, _, _)| on_path(binary))
            .map(|(_, argv, dir)| Step {
                source: "tool-cache",
                estimate: self.size(&dir),
                action: Action::Command(argv.iter().map(ToString::to_string).collect()),
                guard: None,
            })
            .collect();
        steps.sort_by(|a, b| b.estimate.cmp(&a.estimate));
        steps
    }
}

impl Host for RealHost<'_> {
    fn free(&self) -> Option<u64> {
        volumes(self.probe, &self.watched)
            .into_iter()
            .map(|volume| volume.available)
            .min()
    }

    fn plan(&self, source: &str) -> Result<Vec<Step>, String> {
        match source {
            "worktree-target" => self.worktree_targets(),
            "tmp" => self.tmp_entries(),
            "tool-cache" => Ok(self.tool_caches()),
            other => Err(format!("unknown source {other}")),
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
        match (out.code, out.stdout.lines().next()) {
            (_, Some(pid)) if pid.trim().parse::<u32>().is_ok() => {
                Ok(pid.trim().parse::<u32>().ok())
            }
            (1, None) if out.stderr.trim().is_empty() => Ok(None),
            (code, _) => Err(format!("lsof exit {code}")),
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
                let args: Vec<&str> = argv.iter().skip(1).map(String::as_str).collect();
                let out = self.run(&argv[0], &args, CLEANER_WALL)?;
                if out.code == 0 {
                    Ok(())
                } else {
                    Err(format!("exit {}", out.code))
                }
            }
        }
    }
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
/// `greenbelay board --json`.
pub fn gone_worktrees(board: &str, repo: &Path) -> Result<Vec<PathBuf>, String> {
    let value: serde_json::Value =
        serde_json::from_str(board).map_err(|cause| format!("board json: {cause}"))?;
    let here = super::reap::canonical(repo);
    let boards = match &value {
        serde_json::Value::Array(rows) => rows.clone(),
        other => vec![other.clone()],
    };
    let mut found = Vec::new();
    for entry in boards {
        let Some(path) = entry.get("path").and_then(|p| p.as_str()) else {
            continue;
        };
        if super::reap::canonical(Path::new(path)) != here {
            continue;
        }
        for worktree in entry
            .get("worktrees")
            .and_then(|w| w.as_array())
            .into_iter()
            .flatten()
        {
            let Some(wt_path) = worktree.get("path").and_then(|p| p.as_str()) else {
                continue;
            };
            let gone = worktree
                .get("owner")
                .and_then(|owner| owner.get("state"))
                .and_then(|state| state.as_str())
                == Some("gone");
            let wt_path = PathBuf::from(wt_path);
            if gone && super::reap::canonical(&wt_path) != here {
                found.push(wt_path);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests;
