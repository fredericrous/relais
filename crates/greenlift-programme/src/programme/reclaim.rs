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
//! build output. None of these is a source. A whole checkout is one only
//! once origin provably holds its work ([`repository`]).

use std::path::{Path, PathBuf};

use serde_json::json;

use super::Effects;

mod host;
pub mod repository;

use host::DU_WALL;
pub use host::{gone_worktrees, tmp_name_ok, RealHost, TMP_MIN_BYTES};

/// Where regenerable space comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `target/` of linked worktrees whose owner is gone.
    WorktreeTarget,
    /// Each tool's own cache cleaner.
    ToolCache,
    /// Aged entries of the temp directories.
    Tmp,
    /// What an install or a build puts back in an idle checkout.
    RepoOutput,
    /// An idle checkout whose work is all on origin.
    Repository,
}

impl Source {
    /// In the order of their measured yield on this machine, what costs the
    /// most to bring back last.
    pub const ALL: [Source; 5] = [
        Source::WorktreeTarget,
        Source::ToolCache,
        Source::Tmp,
        Source::RepoOutput,
        Source::Repository,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Source::WorktreeTarget => "worktree-target",
            Source::ToolCache => "tool-cache",
            Source::Tmp => "tmp",
            Source::RepoOutput => "repo-output",
            Source::Repository => "repository",
        }
    }
}

/// What one step does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Remove a directory tree or a regular file.
    Remove(PathBuf),
    /// Run a tool's own cleaner.
    Command(Vec<String>),
    /// Remove the build output of a checkout.
    CleanCheckout(PathBuf),
    /// Remove a checkout, which stays on the list of repositories.
    RemoveCheckout(PathBuf),
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Action::Remove(path) | Action::CleanCheckout(path) | Action::RemoveCheckout(path) => {
                path.display().to_string()
            }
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

/// What the gates of one step answer, right before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gated {
    /// The step may run; the bytes it frees when only now measured.
    Clear(Option<u64>),
    /// A gate holds: the target stays, and nothing is wrong.
    Kept(String),
    /// Every gate cleared it, and nobody confirmed its removal; the bytes it
    /// would free.
    Unconfirmed(u64),
    /// A probe could not answer: the target stays.
    Unknown(String),
    /// There is nothing to free after all.
    Nothing,
}

/// Why a step that started did not free its target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// A gate held at the last moment: nothing is wrong.
    Kept(String),
    Failed(String),
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self::Failed(why)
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
    /// Runs the gates of a step, after its guard and before it, in a dry run
    /// too.
    fn gate(&self, _action: &Action, _effects: Effects) -> Gated {
        Gated::Clear(None)
    }
    /// Does the step.
    fn execute(&self, action: &Action) -> Result<(), Refusal>;
}

/// How a step ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Removed(u64),
    WouldFree,
    Busy(u32),
    /// A gate holds it: not trouble.
    Kept(String),
    /// Only a person's confirmation is missing.
    Unconfirmed,
    Unknown(String),
    Failed(String),
}

impl Outcome {
    /// Bytes this outcome freed.
    pub fn freed_bytes(&self) -> u64 {
        match self {
            Outcome::Removed(bytes) => *bytes,
            Outcome::WouldFree
            | Outcome::Busy(_)
            | Outcome::Kept(_)
            | Outcome::Unconfirmed
            | Outcome::Unknown(_)
            | Outcome::Failed(_) => 0,
        }
    }

    /// Why a step was kept or failed, for a person or a program.
    pub fn reason(&self) -> Option<String> {
        match self {
            Outcome::Busy(pid) => Some(format!("pid {pid} holds it")),
            Outcome::Kept(why) | Outcome::Unknown(why) | Outcome::Failed(why) => Some(why.clone()),
            Outcome::Unconfirmed => {
                Some("idle and all on origin; goes only with --yes".to_string())
            }
            Outcome::Removed(_) | Outcome::WouldFree => None,
        }
    }

    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Removed(_) => "removed",
            Outcome::WouldFree => "would free",
            Outcome::Busy(_) => "kept:busy",
            Outcome::Kept(_) | Outcome::Unconfirmed => "kept",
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
            Outcome::WouldFree
            | Outcome::Busy(_)
            | Outcome::Kept(_)
            | Outcome::Unconfirmed
            | Outcome::Unknown(_)
            | Outcome::Failed(_) => self.estimate,
        };
        let why = match &self.outcome {
            Outcome::Busy(pid) => format!(" (pid {pid})"),
            Outcome::Kept(_)
            | Outcome::Unconfirmed
            | Outcome::Unknown(_)
            | Outcome::Failed(_)
            | Outcome::Removed(_)
            | Outcome::WouldFree => self
                .outcome
                .reason()
                .map_or_else(String::new, |why| format!(" ({why})")),
        };
        let size = match &self.outcome {
            // A gate held before anything was measured.
            Outcome::Kept(_) | Outcome::Unconfirmed | Outcome::Unknown(_) if bytes == 0 => {
                String::new()
            }
            Outcome::Kept(_)
            | Outcome::Unconfirmed
            | Outcome::Unknown(_)
            | Outcome::Busy(_)
            | Outcome::Failed(_)
            | Outcome::Removed(_)
            | Outcome::WouldFree => format!("{} ", super::disk_floor::human(bytes)),
        };
        format!(
            "{} {} {size}{}{why}",
            self.source.word(),
            self.label,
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

    /// What a run with `--yes` would add, as the start of a list; empty when
    /// it would add nothing.
    fn confirmable(&self) -> String {
        let waiting: Vec<u64> = self
            .entries
            .iter()
            .filter(|entry| entry.outcome == Outcome::Unconfirmed)
            .map(|entry| entry.estimate)
            .collect();
        let size = if waiting.contains(&0) {
            String::new() // one was not measured
        } else {
            format!(" ({})", super::disk_floor::human(waiting.iter().sum()))
        };
        match waiting.len() {
            0 => String::new(),
            count => format!("run it again with --yes to remove {count} idle checkout(s){size}, "),
        }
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
                    "; still below target: free {now}, need {}; {} kept, {}free space by hand or lower GREENLIFT_DISK_FLOOR_GIB",
                    human(self.target),
                    self.entries
                        .iter()
                        .filter(|entry| {
                            matches!(
                                entry.outcome,
                                Outcome::Busy(_)
                                    | Outcome::Kept(_)
                                    | Outcome::Unconfirmed
                                    | Outcome::Unknown(_)
                                    | Outcome::Failed(_)
                            )
                        })
                        .count(),
                    self.confirmable()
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
    if let Err(refusal) = host.execute(&step.action) {
        let (phase, why) = match &refusal {
            Refusal::Kept(why) => ("kept", why),
            Refusal::Failed(why) => ("failed", why),
        };
        let ledger_note = append(ledger, &outcome_line(phase, None, Some(why)))
            .err()
            .map(|error| format!("ledger: {error}"));
        return Executed {
            outcome: match refusal {
                Refusal::Kept(why) => Outcome::Kept(why),
                Refusal::Failed(why) => Outcome::Failed(why),
            },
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
/// run); `stop` ends a source between two steps and inside its listing: a
/// slow source never takes the turn of the next one.
pub fn reclaim(
    host: &dyn Host,
    target: u64,
    effects: Effects,
    ledger: &Path,
    stop: &dyn Fn(Source) -> bool,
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
        if stop(source) {
            report.notes.push(cut_short(source));
            continue 'sources;
        }
        let plan = match host.plan(source, &|| stop(source)) {
            Ok(plan) => plan,
            Err(why) => {
                report.notes.push(format!("{}: {why}", source.word()));
                continue;
            }
        };
        report.entries.extend(plan.kept);
        if stop(source) {
            report.notes.push(cut_short(source));
            continue 'sources;
        }
        for mut step in plan.steps {
            if stop(source) {
                report.notes.push(cut_short(source));
                continue 'sources;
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
            let gated = match step.guard.as_deref().map(|guard| host.holder(guard)) {
                None | Some(Ok(None)) => host.gate(&step.action, effects),
                Some(Ok(Some(pid))) => {
                    entry.outcome = Outcome::Busy(pid);
                    report.entries.push(entry);
                    continue;
                }
                Some(Err(why)) => Gated::Unknown(why),
            };
            match (gated, effects) {
                (Gated::Nothing, _) => continue,
                (Gated::Kept(why), _) => entry.outcome = Outcome::Kept(why),
                (Gated::Unconfirmed(bytes), _) => {
                    entry.estimate = bytes;
                    entry.outcome = Outcome::Unconfirmed;
                }
                (Gated::Unknown(why), _) => entry.outcome = Outcome::Unknown(why),
                (Gated::Clear(measured), effects) => {
                    step.estimate = measured.unwrap_or(step.estimate);
                    entry.estimate = step.estimate;
                    if effects == Effects::DryRun {
                        simulated = simulated.saturating_add(step.estimate);
                    } else {
                        let done = execute(host, &step, ledger);
                        entry.outcome = done.outcome;
                        report.notes.extend(done.ledger_note);
                    }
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

fn cut_short(source: Source) -> String {
    format!("{}: interrupted or out of time", source.word())
}

#[cfg(test)]
mod tests;
